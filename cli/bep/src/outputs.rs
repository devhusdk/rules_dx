use alloc::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead};
use std::path::Path;

use super::proto::build_event::Payload;
use super::proto::build_event_id::Id;
use super::proto::file::File as FileKind;
use super::proto::{BuildEvent, BuildEventId, NamedSetOfFiles, OutputGroup, TargetComplete};
use super::{
    ArtifactReader, BepError, CollectedArtifact, CollectorConfig, EventGap, EventLedger, Events,
    TargetOutput, configured_test, file_uri_to_path, finished_test, is_bytestream_uri,
    is_path_segment, is_plain_relative, local_path_for_bep_file, target_key,
};

const GAP_KINDS: &[&str] = &["targetConfigured", "targetCompleted"];

#[derive(Debug)]
struct RawFile {
    event: u64,
    name: Option<String>,
    path_prefix: Vec<String>,
    uri: Option<String>,
}

#[derive(Debug)]
struct RawSet {
    children: Vec<String>,
    event: u64,
    files: Vec<RawFile>,
}

#[derive(Debug)]
struct RawCompletion {
    aspect: Option<String>,
    configuration: Option<String>,
    event: u64,
    label: String,
    output_groups: Vec<OutputGroup>,
    success: bool,
}

struct PendingTarget {
    aspect: Option<String>,
    configuration: Option<String>,
    declared: bool,
    event: u64,
    incomplete: bool,
    label: String,
    set_ids: Vec<String>,
    success: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputAccount {
    pub ended: bool,
    pub gaps: Vec<EventGap>,
    pub no_work: Vec<TargetOutput>,
    pub problem: Option<String>,
    pub targets: Vec<TargetOutput>,
}

impl OutputAccount {
    #[inline]
    pub fn missing_events(&self) -> impl Iterator<Item = &EventGap> {
        self.gaps
            .iter()
            .filter(|gap| !gap.is_skipped() && gap.aborted.as_deref() != Some("NO_BUILD"))
    }
}

#[derive(Debug, Default)]
pub struct OutputEvents {
    completions: Vec<RawCompletion>,
    ended: bool,
    error: Option<BepError>,
    expanded: Option<BTreeSet<String>>,
    gaps: Vec<EventGap>,
    sets: BTreeMap<String, RawSet>,
    tail: Option<(u64, String)>,
    test_labels: BTreeSet<String>,
    tests: TestTally,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TestTally {
    pub aborted: usize,
    pub failed: usize,
    pub finished: usize,
}

impl TestTally {
    fn observe(&mut self, event: &BuildEvent) {
        let Some((_, passed)) = finished_test(event) else {
            return;
        };
        if matches!(event.payload, Some(Payload::Aborted(_))) {
            self.aborted = self.aborted.saturating_add(1);
        } else {
            self.finished = self.finished.saturating_add(1);
            self.failed = self.failed.saturating_add(usize::from(!passed));
        }
    }
}

impl OutputEvents {
    #[inline]
    #[must_use]
    pub const fn tests(&self) -> TestTally {
        self.tests
    }

    #[inline]
    #[must_use]
    pub fn filtered_out(&self, target: &str) -> bool {
        self.expanded
            .as_ref()
            .is_some_and(|expanded| !expanded.contains(target))
    }

    #[inline]
    #[must_use]
    pub fn unbuilt_tests(&self) -> BTreeSet<String> {
        self.completions
            .iter()
            .filter(|completion| {
                !completion.success
                    && completion.aspect.is_none()
                    && self.test_labels.contains(&completion.label)
            })
            .filter_map(|completion| target_key(&completion.label))
            .collect()
    }

    #[inline]
    pub fn account(
        &self,
        config: &CollectorConfig,
        artifacts: &dyn ArtifactReader,
        workspace: Option<&Path>,
    ) -> Result<OutputAccount, BepError> {
        let mut pending: Vec<PendingTarget> = Vec::new();
        let mut no_work: Vec<TargetOutput> = Vec::new();
        for completion in &self.completions {
            if config.is_foreign(Some(&completion.label), completion.aspect.as_deref()) {
                continue;
            }
            let (set_ids, incomplete) = output_group_sets(completion, config);
            if completion.success
                && set_ids.is_empty()
                && !mentions_group(&completion.output_groups, config.output_group())
            {
                no_work.push(TargetOutput {
                    label: config.owner_of(&completion.label).to_owned(),
                    aspect: completion.aspect.clone(),
                    configuration: completion.configuration.clone(),
                    success: completion.success,
                    declared: false,
                    incomplete: false,
                    artifacts: Vec::new(),
                });
                continue;
            }
            pending.push(PendingTarget {
                aspect: completion.aspect.clone(),
                configuration: completion.configuration.clone(),
                declared: !set_ids.is_empty(),
                incomplete,
                event: completion.event,
                label: config.owner_of(&completion.label).to_owned(),
                set_ids,
                success: completion.success,
            });
        }
        if let Some(error) = self.error.as_ref() {
            return Err(error.clone());
        }
        let mut outputs = Vec::with_capacity(pending.len());
        for target in &pending {
            let seen = referenced_files(&self.sets, target)?;
            let (found, absent) = target_artifacts(&seen, artifacts, workspace)?;
            let incomplete = target.incomplete || absent.is_some();
            if let Some(error) = absent.filter(|_| target.success) {
                return Err(error);
            }
            outputs.push(TargetOutput {
                label: target.label.clone(),
                aspect: target.aspect.clone(),
                configuration: target.configuration.clone(),
                success: target.success,
                declared: target.declared,
                incomplete,
                artifacts: found,
            });
        }
        outputs.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
        no_work.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
        let owners: BTreeSet<&String> = config.foreign.owners.values().collect();
        let is_checked_owner = |label: Option<&str>| {
            label
                .and_then(target_key)
                .is_some_and(|key| owners.contains(&key))
        };
        Ok(OutputAccount {
            ended: self.ended,
            gaps: self
                .gaps
                .iter()
                .filter(|gap| !config.is_foreign(gap.label.as_deref(), gap.aspect.as_deref()))
                .filter(|gap| !(gap.is_skipped() && is_checked_owner(gap.label.as_deref())))
                .map(|gap| EventGap {
                    label: gap
                        .label
                        .as_deref()
                        .map(|label| config.owner_of(label).to_owned()),
                    ..gap.clone()
                })
                .collect(),
            no_work,
            problem: self
                .tail
                .clone()
                .map(|(event, reason)| format!("event {event}: {reason}")),
            targets: outputs,
        })
    }
}

#[must_use]
#[inline]
pub fn read_output_events<R>(reader: R) -> OutputEvents
where
    R: BufRead,
{
    let mut scan = OutputScan::default();
    let mut stream = Events::new(reader);
    loop {
        match stream.next_event() {
            Ok(Some((number, event))) => {
                if !scan.observe(event, number) {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                scan.fail(error);
                break;
            }
        }
    }
    scan.finish(stream.tail)
}

pub(crate) struct OutputScan {
    events: OutputEvents,
    ledger: EventLedger,
}

impl Default for OutputScan {
    fn default() -> Self {
        Self {
            events: OutputEvents::default(),
            ledger: EventLedger::tracking(GAP_KINDS),
        }
    }
}

impl OutputScan {
    pub(crate) fn fail(&mut self, error: BepError) {
        if self.events.error.is_none() {
            self.events.error = Some(error);
        }
    }

    pub(crate) fn finish(self, tail: Option<(u64, String)>) -> OutputEvents {
        let mut events = self.events;
        if events.error.is_none() {
            events.ended = self.ledger.ended();
            events.gaps = self.ledger.gaps(GAP_KINDS);
            events.tail = tail;
        }
        events
    }

    pub(crate) fn observe(&mut self, event: BuildEvent, number: u64) -> bool {
        if self.events.error.is_some() {
            return false;
        }
        self.ledger.observe(&event);
        if let Err(error) = read_event(event, number, &mut self.events) {
            self.fail(error);
            return false;
        }
        true
    }
}

fn read_event(event: BuildEvent, number: u64, events: &mut OutputEvents) -> Result<(), BepError> {
    if let Some(label) = configured_test(&event) {
        let _new_test = events.test_labels.insert(label.to_owned());
    }
    events.tests.observe(&event);
    let event_id = event.id.and_then(|wrapper| wrapper.id);
    match (event_id, event.payload) {
        (Some(Id::NamedSet(set)), payload) => {
            let files = if let Some(Payload::NamedSetOfFiles(named)) = payload {
                named
            } else {
                NamedSetOfFiles::default()
            };
            read_named_set(files, set.id, number, events);
        }
        (Some(Id::Pattern(_)), Some(Payload::Expanded(_))) => {
            events
                .expanded
                .get_or_insert_default()
                .extend(event.children.into_iter().filter_map(expanded_target));
        }
        (completed_id, Some(Payload::Completed(completed))) => {
            read_completion(completed_id, completed, number, events)?;
        }
        _ => {}
    }
    Ok(())
}

fn expanded_target(child: BuildEventId) -> Option<String> {
    match child.id? {
        Id::TargetConfigured(target) => target_key(&target.label),
        _ => None,
    }
}

fn read_named_set(named: NamedSetOfFiles, set_id: String, number: u64, events: &mut OutputEvents) {
    let files = named
        .files
        .into_iter()
        .map(|file| RawFile {
            event: number,
            name: Some(file.name).filter(|name| !name.is_empty()),
            path_prefix: file.path_prefix,
            uri: match file.file {
                Some(FileKind::Uri(uri)) => Some(uri),
                _ => None,
            },
        })
        .collect();
    let children = named.file_sets.into_iter().map(|child| child.id).collect();
    let _set = events.sets.entry(set_id).or_insert(RawSet {
        children,
        event: number,
        files,
    });
}

fn read_completion(
    id: Option<Id>,
    completed: TargetComplete,
    number: u64,
    events: &mut OutputEvents,
) -> Result<(), BepError> {
    let Some(Id::TargetCompleted(target)) = id else {
        return Err(BepError::MalformedEvent {
            event: number,
            reason: "completed event without target label".to_owned(),
        });
    };
    events.completions.push(RawCompletion {
        aspect: Some(target.aspect).filter(|aspect| !aspect.is_empty()),
        configuration: target
            .configuration
            .map(|configuration| configuration.id)
            .filter(|config_id| !config_id.is_empty()),
        event: number,
        label: target.label,
        output_groups: completed.output_group,
        success: completed.success,
    });
    Ok(())
}

fn output_group_sets(completion: &RawCompletion, config: &CollectorConfig) -> (Vec<String>, bool) {
    let mut set_ids = Vec::new();
    let mut incomplete = false;
    for group in completion
        .output_groups
        .iter()
        .filter(|group| group.name == config.output_group)
    {
        incomplete |= group.incomplete;
        set_ids.extend(group.file_sets.iter().map(|set| set.id.clone()));
    }
    (set_ids, incomplete)
}

type SeenFile = (u64, Option<String>, Vec<String>);

fn referenced_files(
    sets: &BTreeMap<String, RawSet>,
    target: &PendingTarget,
) -> Result<BTreeMap<String, SeenFile>, BepError> {
    let mut seen: BTreeMap<String, SeenFile> = BTreeMap::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<(String, u64)> = target
        .set_ids
        .iter()
        .map(|set_id| (set_id.clone(), target.event))
        .collect();
    while let Some((set_id, event)) = stack.pop() {
        if !visited.insert(set_id.clone()) {
            continue;
        }
        let set = sets.get(&set_id).ok_or_else(|| BepError::MissingNamedSet {
            event,
            id: set_id.clone(),
        })?;
        for file in &set.files {
            let uri = file.uri.clone().ok_or_else(|| BepError::MalformedEvent {
                event: file.event,
                reason: "named set file without uri".to_owned(),
            })?;
            let _entry = seen
                .entry(uri)
                .or_insert_with(|| (file.event, file.name.clone(), file.path_prefix.clone()));
        }
        for child in &set.children {
            stack.push((child.clone(), set.event));
        }
    }
    Ok(seen)
}

fn target_artifacts(
    seen: &BTreeMap<String, (u64, Option<String>, Vec<String>)>,
    artifacts: &dyn ArtifactReader,
    workspace: Option<&Path>,
) -> Result<(Vec<CollectedArtifact>, Option<BepError>), BepError> {
    let mut collected = Vec::with_capacity(seen.len());
    let mut absent = None;
    for (uri, entry) in seen {
        let (event, name, path_prefix) = (entry.0, &entry.1, &entry.2);
        let path = if is_bytestream_uri(uri) {
            let Some(ws) = workspace else {
                return Err(BepError::UnsupportedUri { uri: uri.clone() });
            };
            let Some(file_name) = name.as_deref() else {
                return Err(BepError::UnsupportedUri { uri: uri.clone() });
            };
            if !is_plain_relative(file_name)
                || !path_prefix.iter().all(|part| is_path_segment(part))
            {
                return Err(BepError::MalformedEvent {
                    event,
                    reason: format!(
                        "bytestream file {file_name:?} does not stay under the workspace"
                    ),
                });
            }
            local_path_for_bep_file(ws, path_prefix, file_name)
        } else {
            file_uri_to_path(uri)?
        };
        let unreadable = |error: &io::Error| BepError::UnreadableArtifact {
            path: path.display().to_string(),
            message: error.to_string(),
        };
        match artifacts.read_artifact(&path) {
            Ok(bytes) => collected.push(CollectedArtifact {
                exec_path: path,
                bytes,
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                absent = absent.or_else(|| Some(unreadable(&error)));
            }
            Err(error) => return Err(unreadable(&error)),
        }
    }
    collected.sort_by(|left, right| {
        left.exec_path
            .as_os_str()
            .as_encoded_bytes()
            .cmp(right.exec_path.as_os_str().as_encoded_bytes())
    });
    Ok((collected, absent))
}

fn mentions_group(output_groups: &[OutputGroup], group: &str) -> bool {
    output_groups.iter().any(|entry| entry.name == group)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use dx_path::host::Os;
    use std::collections::HashMap;
    use std::fs;
    use std::io::BufReader;
    use std::io::Cursor;

    use crate::fixture;

    use std::io::ErrorKind;
    use std::io::Read;
    use std::path::PathBuf;

    struct FakeArtifacts {
        files: HashMap<PathBuf, Vec<u8>>,
    }

    impl ArtifactReader for FakeArtifacts {
        fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "missing artifact"))
        }
    }

    struct FsArtifacts;

    impl ArtifactReader for FsArtifacts {
        fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
            fs::read(path)
        }
    }

    fn events(json: &str) -> Cursor<Vec<u8>> {
        fixture::stream(json)
    }

    fn with_undecodable(before: &str, after: &str) -> Cursor<Vec<u8>> {
        let mut bytes = events(before).into_inner();
        bytes.extend_from_slice(&[0x02, 0xff, 0xfe]);
        bytes.extend(events(after).into_inner());
        Cursor::new(bytes)
    }

    fn config() -> CollectorConfig {
        CollectorConfig::new("dx_results").expect("group")
    }

    fn named_set(id: &str, uris: &[String]) -> String {
        let files: Vec<String> = uris
            .iter()
            .map(|uri| format!(r#"{{"name": "result.pb", "uri": "{uri}"}}"#))
            .collect();
        format!(
            r#"{{"id": {{"namedSet": {{"id": "{id}"}}}}, "namedSetOfFiles": {{"files": [{}]}}}}"#,
            files.join(",")
        )
    }

    fn completed(label: &str, success: bool, groups: &str) -> String {
        format!(
            r#"{{"id": {{"targetCompleted": {{"label": "{label}"}}}}, "completed": {{"success": {success}, "outputGroup": [{groups}]}}}}"#
        )
    }

    fn group_ref(name: &str, sets: &[&str]) -> String {
        let refs: Vec<String> = sets
            .iter()
            .map(|set| format!(r#"{{"id": "{set}"}}"#))
            .collect();
        format!(r#"{{"name": "{name}", "fileSets": [{}]}}"#, refs.join(","))
    }

    fn out_uri(rel: &str) -> String {
        let root = if Os::host() == Os::Windows {
            "C:/out"
        } else {
            "out"
        };
        format!("file:///{root}/{rel}")
    }

    fn out_path(rel: &str) -> PathBuf {
        let root = if Os::host() == Os::Windows {
            r"C:\out"
        } else {
            "/out"
        };
        let mut path = PathBuf::from(root);
        for part in rel.split('/').filter(|part| !part.is_empty()) {
            path.push(part);
        }
        path
    }

    #[test]
    fn a_check_target_is_accounted_under_its_owner() {
        let lines = [
            completed("@@//a:x.lint", true, ""),
            completed("//a:y", true, ""),
        ];
        let mut owned = config();
        drop(
            owned
                .foreign
                .owners
                .insert("//a:x.lint".to_owned(), "//a:x".to_owned()),
        );
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let account = read_output_events(events(&lines.join("\n")))
            .account(&owned, &artifacts, None)
            .expect("account");
        let labels: Vec<&str> = account
            .no_work
            .iter()
            .map(|target| target.label.as_str())
            .collect();
        assert_eq!(labels, ["//a:x", "//a:y"]);
    }

    #[test]
    fn foreign_aspects_drop_their_outputs_and_gaps_but_keep_the_rest() {
        let aspect_event = |aspect: &str, success: bool| {
            format!(
                r#"{{"id": {{"targetCompleted": {{"label": "//a:x", "aspect": "{aspect}"}}}}, "completed": {{"success": {success}, "outputGroup": []}}}}"#
            )
        };
        let stream = [
            aspect_event(r#"@@rules_dx+//q:f.bzl%real_lint_aspect[mode=\"fast\"]"#, false),
            aspect_event("@@rules_dx+//q:f.bzl%real_format_aspect", false),
            completed("//a:x", true, ""),
            r#"{"id": {"targetCompleted": {"label": "//a:y", "aspect": "//q:f.bzl%real_lint_aspect"}}, "aborted": {"reason": "ANALYSIS_FAILURE"}}"#.to_owned(),
            r#"{"id": {"buildFinished": {}}, "lastMessage": true}"#.to_owned(),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let foreign = crate::Foreign {
            aspects: ["q:f.bzl%real_lint_aspect".to_owned()].into(),
            ..crate::Foreign::default()
        };
        let account = read_output_events(events(&stream))
            .account(&config().without(foreign), &artifacts, None)
            .expect("account");
        let aspects: Vec<Option<&str>> = account
            .targets
            .iter()
            .chain(&account.no_work)
            .map(|target| target.aspect.as_deref())
            .collect();
        assert_eq!(
            aspects,
            vec![Some("@@rules_dx+//q:f.bzl%real_format_aspect"), None]
        );
        assert!(account.gaps.is_empty(), "{:?}", account.gaps);
        let all = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("all");
        assert_eq!(all.targets.len(), 2);
        assert_eq!(all.gaps.len(), 1);
    }

    #[test]
    fn foreign_labels_drop_their_outputs_and_gaps_in_any_repo_spelling() {
        let stream = [
            completed("@@//a:x", true, ""),
            completed("//a:y", true, ""),
            r#"{"id": {"targetCompleted": {"label": "@//a:x", "aspect": "//q:f.bzl%real_lint_aspect"}}, "aborted": {"reason": "ANALYSIS_FAILURE"}}"#.to_owned(),
            r#"{"id": {"buildFinished": {}}, "lastMessage": true}"#.to_owned(),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let foreign = crate::Foreign {
            labels: ["//a:x".to_owned()].into(),
            ..crate::Foreign::default()
        };
        let account = read_output_events(events(&stream))
            .account(&config().without(foreign), &artifacts, None)
            .expect("account");
        let labels: Vec<&str> = account
            .targets
            .iter()
            .chain(&account.no_work)
            .map(|target| target.label.as_str())
            .collect();
        assert_eq!(labels, ["//a:y"]);
        assert!(account.gaps.is_empty(), "{:?}", account.gaps);
    }

    #[test]
    fn a_test_that_does_not_build_is_foreign_only_without_an_aspect() {
        let configured = |label: &str, size: &str| {
            serde_json::json!({
                "id": {"targetConfigured": {"label": label}},
                "configured": {"targetKind": "rule", "testSize": size},
            })
            .to_string()
        };
        let stream = [
            configured("//a:t", "SMALL"),
            configured("//a:lib", "UNKNOWN"),
            completed("//a:t", false, ""),
            completed("//a:lib", false, ""),
            r#"{"id": {"targetCompleted": {"label": "//a:t", "aspect": "//q:f.bzl%lint"}}, "completed": {}}"#.to_owned(),
            r#"{"id": {"buildFinished": {}}, "lastMessage": true}"#.to_owned(),
        ]
        .join("\n");
        let read = read_output_events(events(&stream));
        assert_eq!(read.unbuilt_tests(), ["//a:t".to_owned()].into());
        let foreign = crate::Foreign {
            unbuilt_tests: read.unbuilt_tests(),
            ..crate::Foreign::default()
        };
        assert!(!foreign.covers_target(Some("//a:t")));
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let account = read
            .account(&config().without(foreign), &artifacts, None)
            .expect("account");
        let left: Vec<(&str, Option<&str>)> = account
            .targets
            .iter()
            .map(|target| (target.label.as_str(), target.aspect.as_deref()))
            .collect();
        assert_eq!(left, [("//a:lib", None), ("//a:t", Some("//q:f.bzl%lint"))]);
    }

    #[test]
    fn tests_count_as_finished_only_with_a_result() {
        let summary = |label: &str, body: &str| {
            format!(r#"{{"id": {{"testSummary": {{"label": "{label}"}}}}, {body}}}"#)
        };
        let stream = [
            summary("//a:ok", r#""testSummary": {"overallStatus": "PASSED"}"#),
            summary("//a:flaky", r#""testSummary": {"overallStatus": "FLAKY"}"#),
            summary("//a:bad", r#""testSummary": {"overallStatus": "FAILED"}"#),
            summary("//a:cut", r#""aborted": {"reason": "USER_INTERRUPTED"}"#),
        ]
        .join("\n");
        assert_eq!(
            read_output_events(events(&stream)).tests(),
            TestTally {
                aborted: 1,
                failed: 1,
                finished: 3,
            }
        );
    }

    #[test]
    fn target_keys_name_main_repo_targets_only() {
        assert_eq!(target_key("//a/b").as_deref(), Some("//a/b:b"));
        assert_eq!(target_key("@@//a:x").as_deref(), Some("//a:x"));
        for pattern in [
            "//a/...",
            "//a:all",
            "//a:*",
            "//...",
            "@@rules_dx+//a:x",
            ":x",
        ] {
            assert_eq!(target_key(pattern), None, "{pattern}");
        }
    }

    #[test]
    fn empty_group_rejected() {
        assert_eq!(
            CollectorConfig::new("").expect_err("empty"),
            BepError::EmptyOutputGroup
        );
    }

    #[test]
    fn display_is_human_readable() {
        assert_eq!(
            BepError::EmptyOutputGroup.to_string(),
            "empty output group: want a non-empty output group name"
        );
        assert_eq!(
            BepError::MalformedEvent {
                event: 3,
                reason: "undecodable event: boom".to_owned(),
            }
            .to_string(),
            "malformed event 3: undecodable event: boom"
        );
        assert_eq!(
            BepError::UnsupportedUri {
                uri: "bytestream://x".to_owned(),
            }
            .to_string(),
            "unsupported artifact URI \"bytestream://x\": want a local file:// URI"
        );
        assert_eq!(
            BepError::MissingNamedSet {
                event: 2,
                id: "1".to_owned(),
            }
            .to_string(),
            "missing named set \"1\" referenced by event 2"
        );
        assert_eq!(
            BepError::UnreadableArtifact {
                path: "/tmp/a".to_owned(),
                message: "boom".to_owned(),
            }
            .to_string(),
            "unreadable artifact /tmp/a: boom"
        );
        for err in [
            BepError::EmptyOutputGroup,
            BepError::MalformedEvent {
                event: 1,
                reason: "x".to_owned(),
            },
        ] {
            assert!(!err.to_string().contains("BepError"));
            assert!(!err.to_string().contains("EmptyOutputGroup {"));
            assert!(!err.to_string().contains("MalformedEvent {"));
        }
    }

    #[test]
    fn unreadable_stream_lines_fail() {
        struct FailRead;
        impl Read for FailRead {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(ErrorKind::BrokenPipe, "boom"))
            }
        }
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = read_output_events(BufReader::new(FailRead))
            .account(&config(), &artifacts, None)
            .expect_err("unreadable line");
        assert!(matches!(err, BepError::MalformedEvent { .. }));
    }

    fn one_target_stream() -> String {
        [
            r#"{"id": {"namedSet": {"id": "1"}}}"#.to_owned(),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n")
    }

    fn no_artifacts() -> FakeArtifacts {
        FakeArtifacts {
            files: HashMap::new(),
        }
    }

    #[test]
    fn account_keeps_targets_before_a_cut_off_last_event() {
        let last = r#"{"id":{"buildFinished":{}},"lastMessage":true}"#;
        let mut bytes = events(&format!("{}\n{last}", one_target_stream())).into_inner();
        let _last = bytes.pop();
        let account = read_output_events(Cursor::new(bytes))
            .account(&config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        assert_eq!(account.targets[0].label, "//q:a");
        let problem = account.problem.expect("problem");
        assert!(problem.starts_with("event 3: cut off"), "{problem}");
        assert!(!account.ended);
    }

    #[test]
    fn account_skips_an_undecodable_event_mid_stream_and_reports_it() {
        let stream = with_undecodable("", &one_target_stream());
        let account = read_output_events(stream)
            .account(&config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        let problem = account.problem.expect("problem");
        assert!(problem.starts_with("event 1: undecodable"), "{problem}");
    }

    #[test]
    fn an_incomplete_group_marks_the_target_incomplete() {
        let group = r#"{"name": "dx_results", "incomplete": true, "fileSets": [{"id": "1"}]}"#;
        let stream = [
            r#"{"id": {"namedSet": {"id": "1"}}}"#.to_owned(),
            completed("//q:a", true, group),
        ]
        .join("\n");
        let account = read_output_events(events(&stream))
            .account(&config(), &no_artifacts(), None)
            .expect("account");
        assert!(account.targets[0].incomplete);
    }

    #[test]
    fn account_without_problem_on_clean_stream() {
        let stream = format!("{}\n\n", one_target_stream());
        let account = read_output_events(events(&stream))
            .account(&config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        assert_eq!(account.problem, None);
    }

    #[test]
    fn named_set_without_files_resolves_empty() {
        let stream = [
            r#"{"id": {"namedSet": {"id": "1"}}}"#.to_owned(),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts, Vec::<CollectedArtifact>::new());
    }

    fn modern_set(id: &str, body: &str) -> String {
        format!(r#"{{"id": {{"namedSet": {{"id": "{id}"}}}}, "namedSetOfFiles": {body}}}"#)
    }

    #[test]
    fn modern_named_set_id_collects() {
        let body = format!(
            r#"{{"files": [{{"name": "result.pb", "uri": "{}"}}]}}"#,
            out_uri("a.pb")
        );
        let stream = [
            modern_set("1", &body),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![9])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts.len(), 1);
        assert_eq!(got[0].artifacts[0].bytes, vec![9]);
    }

    #[test]
    fn nested_child_sets_resolve_transitively() {
        let child = format!(
            r#"{{"files": [{{"name": "b.pb", "uri": "{}"}}]}}"#,
            out_uri("b.pb")
        );
        let parent = format!(
            r#"{{"files": [{{"name": "a.pb", "uri": "{}"}}], "fileSets": [{{"id": "2"}}]}}"#,
            out_uri("a.pb")
        );
        let stream = [
            modern_set("2", &child),
            modern_set("1", &parent),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![1]), (out_path("b.pb"), vec![2])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts.len(), 2);
        assert_eq!(got[0].artifacts[0].exec_path, out_path("a.pb"));
        assert_eq!(got[0].artifacts[1].exec_path, out_path("b.pb"));
    }

    #[test]
    fn missing_child_set_fails() {
        let parent = r#"{"files": [], "fileSets": [{"id": "9"}]}"#;
        let stream = [
            modern_set("1", parent),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect_err("missing child");
        assert_eq!(
            err,
            BepError::MissingNamedSet {
                event: 1,
                id: "9".to_owned(),
            }
        );
    }

    #[test]
    fn child_set_without_id_fails() {
        let parent = r#"{"files": [], "fileSets": [{}]}"#;
        let stream = [
            modern_set("1", parent),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let err = read_output_events(events(&stream))
            .account(&config(), &no_artifacts(), None)
            .expect_err("child id");
        assert_eq!(
            err,
            BepError::MissingNamedSet {
                event: 1,
                id: String::new(),
            }
        );
    }

    #[test]
    fn repeated_set_reference_resolves_once() {
        let body = format!(
            r#"{{"files": [{{"name": "a.pb", "uri": "{}"}}], "fileSets": [{{"id": "1"}}]}}"#,
            out_uri("a.pb")
        );
        let stream = [
            modern_set("1", &body),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![1])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts.len(), 1);
    }

    #[test]
    fn malformed_completed_events_fail() {
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let missing_target = r#"{"id": {}, "completed": {"success": true}}"#;
        assert!(matches!(
            read_output_events(events(missing_target)).account(&config(), &artifacts, None),
            Err(BepError::MalformedEvent { .. })
        ));
    }

    #[test]
    fn aborted_completed_events_collect_as_failed() {
        let stream = [
            r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": {}}"#.to_owned(),
            r#"{"id": {"targetCompleted": {"label": "//q:b"}}, "completed": {"success": false}}"#
                .to_owned(),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 2);
        for output in &got {
            assert!(!output.success);
            assert_eq!(output.artifacts, Vec::<CollectedArtifact>::new());
        }
    }

    #[test]
    fn successful_target_without_group_is_skipped() {
        let stream = [
            r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": {"success": true}}"#
                .to_owned(),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got, Vec::<TargetOutput>::new());
    }

    #[test]
    fn failed_targets_keep_the_files_they_built() {
        let complete = group_ref("dx_results", &["1"]);
        let partial = complete.replace(r#""name""#, r#""incomplete": true, "name""#);
        let both = [("a.pb", 1), ("b.pb", 2)];
        for aspect in [None, Some("//q:defs.bzl%checks")] {
            for (case, group, on_disk, incomplete) in [
                ("complete", &complete, &both[..], false),
                ("incomplete group", &partial, &both[..], true),
                ("one file missing", &complete, &both[..1], true),
                ("every file missing", &complete, &[], true),
            ] {
                let id = serde_json::json!({"label": "//q:a", "aspect": aspect.unwrap_or("")});
                let stream = [
                    named_set("1", &both.map(|(name, _)| out_uri(name))),
                    completed("//q:a", false, group)
                        .replace(r#"{"label": "//q:a"}"#, &id.to_string()),
                ]
                .join("\n");
                let artifacts = FakeArtifacts {
                    files: on_disk
                        .iter()
                        .map(|&(name, byte)| (out_path(name), vec![byte]))
                        .collect(),
                };
                let account = read_output_events(events(&stream))
                    .account(&config(), &artifacts, None)
                    .expect(case);
                assert_eq!(account.no_work, [], "{case}");
                let [target] = account.targets.as_slice() else {
                    panic!("{case}: {:?}", account.targets);
                };
                assert_eq!(target.aspect.as_deref(), aspect, "{case}");
                assert!(!target.success, "{case}");
                assert_eq!(target.incomplete, incomplete, "{case}");
                let read: Vec<(PathBuf, Vec<u8>)> = target
                    .artifacts
                    .iter()
                    .map(|artifact| (artifact.exec_path.clone(), artifact.bytes.clone()))
                    .collect();
                let want: Vec<(PathBuf, Vec<u8>)> = on_disk
                    .iter()
                    .map(|&(name, byte)| (out_path(name), vec![byte]))
                    .collect();
                assert_eq!(read, want, "{case}");
            }
        }
    }

    #[test]
    fn a_file_of_a_failed_target_that_cannot_be_read_fails() {
        struct Denied;
        impl ArtifactReader for Denied {
            fn read_artifact(&self, _path: &Path) -> io::Result<Vec<u8>> {
                Err(io::Error::new(ErrorKind::PermissionDenied, "denied"))
            }
        }
        let stream = [
            named_set("1", &[out_uri("a.pb")]),
            completed("//q:a", false, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let error = read_output_events(events(&stream))
            .account(&config(), &Denied, None)
            .expect_err("denied");
        assert!(matches!(error, BepError::UnreadableArtifact { .. }));
    }

    #[test]
    fn group_without_filesets_reports_no_artifacts() {
        let stream = [completed("//q:a", true, r#"{"name": "dx_results"}"#)].join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert!(got[0].success);
        assert_eq!(got[0].artifacts, Vec::<CollectedArtifact>::new());
    }

    #[test]
    fn named_set_file_without_uri_fails() {
        let stream = [
            r#"{"id": {"namedSet": {"id": "1"}}, "namedSetOfFiles": {"files": [{}]}}"#.to_owned(),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect_err("uri missing");
        assert!(matches!(err, BepError::MalformedEvent { .. }));
    }

    #[test]
    fn artifacts_sort_by_path_bytes() {
        let stream = [
            named_set("1", &[out_uri("b.pb"), out_uri("a.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![1]), (out_path("b.pb"), vec![2])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got[0].artifacts.len(), 2);
        assert_eq!(got[0].artifacts[0].exec_path, out_path("a.pb"));
        assert_eq!(got[0].artifacts[1].exec_path, out_path("b.pb"));
    }

    #[test]
    fn collects_reported_artifacts_only() {
        let stream = [
            named_set("1", &[out_uri("a.pb")]),
            named_set("2", &[out_uri("unrelated.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
            completed("//q:b", true, &group_ref("other_group", &["2"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![1, 2, 3])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].label, "//q:a");
        assert!(got[0].success);
        assert_eq!(got[0].artifacts.len(), 1);
        assert_eq!(got[0].artifacts[0].exec_path, out_path("a.pb"));
        assert_eq!(got[0].artifacts[0].bytes, vec![1, 2, 3]);
    }

    #[test]
    fn records_sort_by_label_bytes() {
        let stream = [
            named_set("1", &[out_uri("b.pb")]),
            named_set("2", &[out_uri("a.pb")]),
            completed("//q:b", true, &group_ref("dx_results", &["1"])),
            completed("//q:a", true, &group_ref("dx_results", &["2"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![1]), (out_path("b.pb"), vec![2])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].label, "//q:a");
        assert_eq!(got[1].label, "//q:b");
    }

    #[test]
    fn failed_targets_keep_partial_records_without_reads() {
        let stream = completed("//q:a", false, "");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert!(!got[0].success);
        assert_eq!(got[0].artifacts, Vec::<CollectedArtifact>::new());
    }

    #[test]
    fn successful_targets_without_group_are_skipped() {
        let stream = completed("//q:a", true, &group_ref("other_group", &["9"]));
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got, Vec::<TargetOutput>::new());
    }

    #[test]
    fn malformed_lines_fail_collection() {
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let account = read_output_events(with_undecodable("", ""))
            .account(&config(), &artifacts, None)
            .expect("undecodable event");
        assert_eq!(account.targets, Vec::<TargetOutput>::new());
        assert!(
            account
                .problem
                .is_some_and(|problem| problem.starts_with("event 1:"))
        );
        let err = read_output_events(events(r#"{"completed": {"success": true}}"#))
            .account(&config(), &artifacts, None)
            .expect_err("no id");
        assert!(matches!(err, BepError::MalformedEvent { .. }));
    }

    #[test]
    fn missing_named_set_fails() {
        let stream = completed("//q:a", true, &group_ref("dx_results", &["ghost"]));
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        assert_eq!(
            read_output_events(events(&stream))
                .account(&config(), &artifacts, None)
                .expect_err("missing set"),
            BepError::MissingNamedSet {
                event: 1,
                id: "ghost".to_owned(),
            }
        );
    }

    #[test]
    fn remote_uris_fail_without_network_fetch() {
        struct NoReadReader {
            reads: Cell<usize>,
        }
        impl ArtifactReader for NoReadReader {
            fn read_artifact(&self, _path: &Path) -> io::Result<Vec<u8>> {
                self.reads.set(self.reads.get() + 1);
                Err(io::Error::new(
                    ErrorKind::Unsupported,
                    "reader must not be reached",
                ))
            }
        }
        let stream = [
            named_set("1", &["bytestream://remote/cache/a.pb".to_owned()]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let reader = NoReadReader {
            reads: Cell::new(0),
        };
        let err = read_output_events(events(&stream))
            .account(&config(), &reader, None)
            .expect_err("remote");
        assert_eq!(
            err,
            BepError::UnsupportedUri {
                uri: "bytestream://remote/cache/a.pb".to_owned()
            }
        );
        assert_eq!(reader.reads.get(), 0);
        let probe = NoReadReader {
            reads: Cell::new(0),
        };
        let _error = probe.read_artifact(Path::new("/out/a.pb")).unwrap_err();
        assert_eq!(probe.reads.get(), 1);
    }

    #[test]
    fn reports_read_the_filenames_their_uris_name() {
        let dir = dx_test_scratch::tempdir("dx-bep-");
        let root = dx_path::manifest(dir.path());
        let all = [
            ("a b.pb", "a%20b.pb"),
            ("a%20b.pb", "a%2520b.pb"),
            ("a#b.pb", "a%23b.pb"),
            ("a?b.pb", "a%3Fb.pb"),
        ];
        let names = &all[..if Os::host() == Os::Windows { 2 } else { 4 }];
        let mut uris = Vec::new();
        for &(name, escaped) in names {
            let path = dir.path().join(name);
            fs::write(&path, name.as_bytes()).expect("write");
            uris.push(format!(
                "file:///{}/{escaped}",
                root.trim_start_matches('/')
            ));
        }
        let stream = [
            named_set("1", &uris),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let got = read_output_events(events(&stream))
            .account(&config(), &FsArtifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts.len(), names.len());
        let mut read = got[0]
            .artifacts
            .iter()
            .map(|artifact| (artifact.exec_path.clone(), artifact.bytes.clone()))
            .collect::<Vec<_>>();
        read.sort();
        let mut want = names
            .iter()
            .map(|&(name, _)| {
                let path = dir.path().join(name);
                let bytes = fs::read(&path).expect("read");
                (path, bytes)
            })
            .collect::<Vec<_>>();
        want.sort();
        assert_eq!(read, want);
    }

    #[test]
    fn bytestream_falls_back_to_workspace_local_copy() {
        let dir = dx_test_scratch::tempdir("dx-bep-");
        let ws = dir.path();
        let local = ws
            .join("bazel-out")
            .join("k8-fastbuild")
            .join("bin")
            .join("q/a.pb");
        fs::create_dir_all(local.parent().expect("parent")).expect("dirs");
        fs::write(&local, b"cached-bytes").expect("write");
        let file = r#"{"name": "q/a.pb", "uri": "bytestream://remote.buildbuddy.io/blobs/abc/12", "pathPrefix": ["bazel-out", "k8-fastbuild", "bin"]}"#;
        let stream = [
            format!(
                r#"{{"id": {{"namedSet": {{"id": "1"}}}}, "namedSetOfFiles": {{"files": [{file}]}}}}"#
            ),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(local.clone(), b"cached-bytes".to_vec())]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, Some(ws))
            .expect("fallback")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts.len(), 1);
        assert_eq!(got[0].artifacts[0].bytes, b"cached-bytes".to_vec());
        assert_eq!(got[0].artifacts[0].exec_path, local);
    }

    #[test]
    fn bytestream_without_name_or_workspace_fails_closed() {
        let file = r#"{"uri": "bytestream://remote.buildbuddy.io/blobs/abc/12", "pathPrefix": ["bazel-out"]}"#;
        let stream = [
            format!(
                r#"{{"id": {{"namedSet": {{"id": "1"}}}}, "namedSetOfFiles": {{"files": [{file}]}}}}"#
            ),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let dir = dx_test_scratch::tempdir("dx-bep-");
        let nameless_err = read_output_events(events(&stream))
            .account(&config(), &artifacts, Some(dir.path()))
            .expect_err("nameless bytestream must fail");
        assert!(matches!(nameless_err, BepError::UnsupportedUri { .. }));
        let err = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect_err("no workspace");
        assert!(matches!(err, BepError::UnsupportedUri { .. }));
    }

    #[test]
    fn unreadable_reported_files_fail() {
        let stream = [
            named_set("1", &[out_uri("missing.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect_err("missing");
        assert!(matches!(err, BepError::UnreadableArtifact { .. }));
    }

    #[test]
    fn duplicate_artifacts_deduplicated() {
        struct CountingReader {
            reads: Cell<usize>,
        }
        impl ArtifactReader for CountingReader {
            fn read_artifact(&self, _path: &Path) -> io::Result<Vec<u8>> {
                self.reads.set(self.reads.get() + 1);
                Ok(vec![7])
            }
        }
        let stream = [
            named_set("1", &[out_uri("a.pb")]),
            named_set("2", &[out_uri("a.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1", "2"])),
        ]
        .join("\n");
        let reader = CountingReader {
            reads: Cell::new(0),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &reader, None)
            .expect("collect")
            .targets;
        assert_eq!(got[0].artifacts.len(), 1);
        assert_eq!(reader.reads.get(), 1);
    }

    #[test]
    fn unknown_events_are_ignored() {
        let stream = [
            r#"{"id": {"progress": {}}, "progress": {"stdout": "noise"}}"#.to_owned(),
            r#"{"id": {"buildFinished": {}}, "finished": {"exitCode": {"name": "SUCCESS"}}}"#
                .to_owned(),
            named_set("1", &[out_uri("a.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![9])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn set_definition_order_does_not_matter() {
        let stream = [
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
            named_set("1", &[out_uri("a.pb")]),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![5])]),
        };
        let got = read_output_events(events(&stream))
            .account(&config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got[0].artifacts[0].bytes, vec![5]);
    }

    #[test]
    fn bytestream_names_and_prefixes_stay_under_the_workspace() {
        let dir = dx_test_scratch::tempdir("dx-bep-");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let abs = if Os::host() == Os::Windows {
            r"C:\\x.pb"
        } else {
            "/x.pb"
        };
        for (name, prefix) in [
            (abs, r#"["bin"]"#),
            ("../x.pb", r#"["bin"]"#),
            ("a/../../x.pb", r#"["bin"]"#),
            ("x.pb", r#"[".."]"#),
            ("x.pb", r#"["/etc"]"#),
        ] {
            let escaped = name.replace('\\', "\\\\");
            let file = format!(
                r#"{{"name": "{escaped}", "uri": "bytestream://r/blobs/a/1", "pathPrefix": {prefix}}}"#
            );
            let stream = [
                format!(
                    r#"{{"id": {{"namedSet": {{"id": "1"}}}}, "namedSetOfFiles": {{"files": [{file}]}}}}"#
                ),
                completed("//q:a", true, &group_ref("dx_results", &["1"])),
            ]
            .join("\n");
            let result = read_output_events(events(&stream)).account(
                &config(),
                &artifacts,
                Some(dir.path()),
            );
            assert!(
                matches!(result, Err(BepError::MalformedEvent { .. })),
                "{name} {prefix}: {result:?}"
            );
        }
    }

    #[test]
    fn one_read_accounts_for_each_group() {
        let stream = [
            r#"{"id":{"targetConfigured":{"label":"//a:x"}},"children":[{"targetCompleted":{"label":"//a:x"}},{"targetCompleted":{"label":"//b:y"}}]}"#.to_owned(),
            named_set("1", &[out_uri("r.pb")]),
            named_set("2", &[out_uri("s.txt")]),
            completed(
                "//a:x",
                true,
                &format!("{},{}", group_ref("dx_results", &["1"]), group_ref("dx_skips", &["2"])),
            ),
        ]
        .join("\n");
        let finished = r#"{"id":{"buildFinished":{}},"lastMessage":true}"#;
        let artifacts = FakeArtifacts {
            files: [
                (out_path("r.pb"), b"r".to_vec()),
                (out_path("s.txt"), b"s".to_vec()),
            ]
            .into(),
        };
        let events = read_output_events(with_undecodable(&stream, finished));
        let account =
            |config: &CollectorConfig| events.account(config, &artifacts, None).expect("account");
        for (group, bytes) in [("dx_results", b"r"), ("dx_skips", b"s")] {
            let got = account(&CollectorConfig::new(group).expect("group"));
            assert_eq!(got.targets.len(), 1, "{group}");
            assert_eq!(got.targets[0].artifacts[0].bytes, bytes, "{group}");
            assert!(got.ended, "{group}");
            assert_eq!(got.gaps.len(), 1, "{group}");
            assert_eq!(got.gaps[0].label.as_deref(), Some("//b:y"), "{group}");
            let problem = got.problem.expect("problem");
            assert!(problem.starts_with("event 5: undecodable"), "{problem}");
        }
        let links = account(&CollectorConfig::new("dx_links").expect("group"));
        assert_eq!(links.targets, Vec::<TargetOutput>::new());
        assert_eq!(links.no_work[0].label, "//a:x");
        let foreign = crate::Foreign {
            labels: ["//a:x".to_owned(), "//b:y".to_owned()].into(),
            ..crate::Foreign::default()
        };
        let none = account(&config().without(foreign));
        assert!(none.targets.is_empty() && none.no_work.is_empty() && none.gaps.is_empty());
    }
}
