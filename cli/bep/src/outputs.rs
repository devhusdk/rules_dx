use alloc::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;
use std::path::Path;

use serde_json::Value;

use super::{
    ArtifactReader, BepError, CollectedArtifact, CollectorConfig, EventGap, EventLedger,
    EventLines, TargetOutput, file_uri_to_path, is_bytestream_uri, is_path_segment,
    is_plain_relative, local_path_for_bep_file,
};

#[derive(Debug)]
struct RawFile {
    line: u64,
    uri: Option<String>,
    name: Option<String>,
    path_prefix: Vec<String>,
}

#[derive(Debug)]
struct RawSet {
    line: u64,
    files: Vec<RawFile>,
    children: Vec<String>,
}

#[derive(Debug)]
struct RawCompletion {
    line: u64,
    label: String,
    aspect: Option<String>,
    configuration: Option<String>,
    success: bool,
    output_groups: Option<Value>,
}

struct PendingTarget {
    line: u64,
    label: String,
    aspect: Option<String>,
    configuration: Option<String>,
    success: bool,
    declared: bool,
    incomplete: bool,
    set_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
/// Output account.
pub struct OutputAccount {
    /// The targets.
    pub targets: Vec<TargetOutput>,
    /// The no work.
    pub no_work: Vec<TargetOutput>,
    /// The ended.
    pub ended: bool,
    /// The gaps.
    pub gaps: Vec<EventGap>,
    /// The problem.
    pub problem: Option<String>,
}

#[derive(Debug, Default)]
/// Output events.
pub struct OutputEvents {
    sets: BTreeMap<String, RawSet>,
    completions: Vec<RawCompletion>,
    ended: bool,
    gaps: Vec<EventGap>,
    tail: Option<(u64, String)>,
    error: Option<BepError>,
}

fn named_set_id(id: &serde_json::Map<String, Value>) -> Option<&str> {
    for key in ["namedSet", "namedSetOfFiles"] {
        if let Some(set_id) = id
            .get(key)
            .and_then(Value::as_object)
            .and_then(|named| named.get("id"))
            .and_then(Value::as_str)
        {
            return Some(set_id);
        }
    }
    None
}

/// Collect account.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn collect_account<R>(
    reader: R,
    config: &CollectorConfig,
    artifacts: &dyn ArtifactReader,
    workspace: Option<&Path>,
) -> Result<OutputAccount, BepError>
where
    R: BufRead,
{
    read_output_events(reader).account(config, artifacts, workspace)
}

#[must_use]
/// Read output events.
#[inline]
pub fn read_output_events<R>(reader: R) -> OutputEvents
where
    R: BufRead,
{
    let mut events = OutputEvents::default();
    let mut ledger = EventLedger::default();
    let mut lines = EventLines::new(reader);
    if let Err(error) = read_events(&mut lines, &mut events, &mut ledger) {
        events.error = Some(error);
        return events;
    }
    events.ended = ledger.ended();
    events.gaps = ledger.gaps(&["targetConfigured", "targetCompleted"]);
    events.tail = lines.tail;
    events
}

fn read_events<R>(
    lines: &mut EventLines<R>,
    events: &mut OutputEvents,
    ledger: &mut EventLedger,
) -> Result<(), BepError>
where
    R: BufRead,
{
    for next in lines.by_ref() {
        let (line_no, mut event) = next?;
        let object = event
            .as_object_mut()
            .ok_or_else(|| BepError::MalformedEvent {
                line: line_no,
                reason: "event must be a JSON object".to_owned(),
            })?;
        let id = object.get("id").and_then(Value::as_object).ok_or_else(|| {
            BepError::MalformedEvent {
                line: line_no,
                reason: "event without id".to_owned(),
            }
        })?;
        ledger.observe(object);
        if let Some(set_id) = named_set_id(id) {
            let named = object.get("namedSetOfFiles").and_then(Value::as_object);
            let mut raw = Vec::new();
            if let Some(files) = named.and_then(|named| named.get("files")) {
                let files = files.as_array().ok_or_else(|| BepError::MalformedEvent {
                    line: line_no,
                    reason: "named set files must be an array".to_owned(),
                })?;
                for file in files {
                    let obj = file.as_object();
                    let uri = obj
                        .and_then(|entry| entry.get("uri"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let name = obj
                        .and_then(|entry| entry.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let mut path_prefix = Vec::new();
                    if let Some(prefix) = obj
                        .and_then(|entry| entry.get("pathPrefix"))
                        .and_then(Value::as_array)
                    {
                        for part in prefix {
                            if let Some(text) = part.as_str() {
                                path_prefix.push(text.to_owned());
                            }
                        }
                    }
                    raw.push(RawFile {
                        line: line_no,
                        uri,
                        name,
                        path_prefix,
                    });
                }
            }
            let mut children = Vec::new();
            if let Some(sets) = named.and_then(|named| named.get("fileSets")) {
                let sets = sets.as_array().ok_or_else(|| BepError::MalformedEvent {
                    line: line_no,
                    reason: "named set fileSets must be an array".to_owned(),
                })?;
                for child in sets {
                    let child_id = child
                        .as_object()
                        .and_then(|set| set.get("id"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| BepError::MalformedEvent {
                            line: line_no,
                            reason: "named set child without id".to_owned(),
                        })?;
                    children.push(child_id.to_owned());
                }
            }
            let _set = events.sets.entry(set_id.to_owned()).or_insert(RawSet {
                line: line_no,
                files: raw,
                children,
            });
        }
        let Some(completed) = object.get("completed") else {
            continue;
        };
        if completed.is_null() {
            continue;
        }
        let completed = completed
            .as_object()
            .ok_or_else(|| BepError::MalformedEvent {
                line: line_no,
                reason: "completed must be an object".to_owned(),
            })?;
        let target_id = id.get("targetCompleted").and_then(Value::as_object);
        let label = target_id
            .and_then(|target| target.get("label"))
            .and_then(Value::as_str)
            .ok_or_else(|| BepError::MalformedEvent {
                line: line_no,
                reason: "completed event without target label".to_owned(),
            })?
            .to_owned();
        let aspect = target_id
            .and_then(|target| target.get("aspect"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let configuration = target_id
            .and_then(|target| target.get("configuration"))
            .and_then(Value::as_object)
            .and_then(|configuration| configuration.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let success = completed
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let output_groups = if success {
            object
                .get_mut("completed")
                .and_then(Value::as_object_mut)
                .and_then(|completed| completed.remove("outputGroup"))
        } else {
            None
        };
        events.completions.push(RawCompletion {
            line: line_no,
            label,
            aspect,
            configuration,
            success,
            output_groups,
        });
    }
    Ok(())
}

impl OutputEvents {
    /// Account.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
            let line_no = completion.line;
            let mut set_ids = Vec::new();
            let mut declared = false;
            let mut incomplete = false;
            if let Some(groups) = &completion.output_groups {
                let groups = groups.as_array().ok_or_else(|| BepError::MalformedEvent {
                    line: line_no,
                    reason: "outputGroup must be an array".to_owned(),
                })?;
                for group in groups {
                    let group = group.as_object().ok_or_else(|| BepError::MalformedEvent {
                        line: line_no,
                        reason: "output group must be an object".to_owned(),
                    })?;
                    if group.get("name").and_then(Value::as_str) != Some(&config.output_group) {
                        continue;
                    }
                    if group.get("incomplete").and_then(Value::as_bool) == Some(true) {
                        incomplete = true;
                    }
                    if let Some(file_sets) = group.get("fileSets") {
                        let file_sets =
                            file_sets
                                .as_array()
                                .ok_or_else(|| BepError::MalformedEvent {
                                    line: line_no,
                                    reason: "fileSets must be an array".to_owned(),
                                })?;
                        for set in file_sets {
                            let set_id = set
                                .as_object()
                                .and_then(|set| set.get("id"))
                                .and_then(Value::as_str)
                                .ok_or_else(|| BepError::MalformedEvent {
                                    line: line_no,
                                    reason: "file set without id".to_owned(),
                                })?;
                            set_ids.push(set_id.to_owned());
                            declared = true;
                        }
                    }
                }
            }
            if completion.success
                && set_ids.is_empty()
                && !mentions_group(completion.output_groups.as_ref(), config.output_group())
            {
                no_work.push(TargetOutput {
                    label: completion.label.clone(),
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
                line: line_no,
                label: completion.label.clone(),
                aspect: completion.aspect.clone(),
                configuration: completion.configuration.clone(),
                success: completion.success,
                declared,
                incomplete,
                set_ids,
            });
        }
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        let sets = &self.sets;
        let mut outputs = Vec::with_capacity(pending.len());
        for target in &pending {
            let mut seen: BTreeMap<String, (u64, Option<String>, Vec<String>)> = BTreeMap::new();
            let mut visited: BTreeSet<String> = BTreeSet::new();
            let mut stack: Vec<(String, u64)> = target
                .set_ids
                .iter()
                .map(|set_id| (set_id.clone(), target.line))
                .collect();
            while let Some((set_id, line)) = stack.pop() {
                if !visited.insert(set_id.clone()) {
                    continue;
                }
                let set = sets.get(&set_id).ok_or_else(|| BepError::MissingNamedSet {
                    id: set_id.clone(),
                    line,
                })?;
                for file in &set.files {
                    let uri = file.uri.clone().ok_or_else(|| BepError::MalformedEvent {
                        line: file.line,
                        reason: "named set file without uri".to_owned(),
                    })?;
                    let _entry = seen.entry(uri).or_insert_with(|| {
                        (file.line, file.name.clone(), file.path_prefix.clone())
                    });
                }
                for child in &set.children {
                    stack.push((child.clone(), set.line));
                }
            }
            let mut collected = Vec::with_capacity(seen.len());
            for (uri, (line, name, path_prefix)) in &seen {
                let path = if is_bytestream_uri(uri) {
                    let Some(ws) = workspace else {
                        return Err(BepError::UnsupportedUri { uri: uri.clone() });
                    };
                    let Some(file_name) = name else {
                        return Err(BepError::UnsupportedUri { uri: uri.clone() });
                    };
                    if !is_plain_relative(file_name)
                        || !path_prefix.iter().all(|part| is_path_segment(part))
                    {
                        return Err(BepError::MalformedEvent {
                            line: *line,
                            reason: format!(
                                "bytestream file {file_name:?} does not stay under the workspace"
                            ),
                        });
                    }
                    local_path_for_bep_file(ws, path_prefix, file_name)
                } else {
                    file_uri_to_path(uri)?
                };
                let bytes = artifacts.read_artifact(&path).map_err(|error| {
                    BepError::UnreadableArtifact {
                        path: path.display().to_string(),
                        message: error.to_string(),
                    }
                })?;
                collected.push(CollectedArtifact {
                    exec_path: path,
                    bytes,
                });
            }
            collected.sort_by(|left, right| {
                left.exec_path
                    .as_os_str()
                    .as_encoded_bytes()
                    .cmp(right.exec_path.as_os_str().as_encoded_bytes())
            });
            outputs.push(TargetOutput {
                label: target.label.clone(),
                aspect: target.aspect.clone(),
                configuration: target.configuration.clone(),
                success: target.success,
                declared: target.declared,
                incomplete: target.incomplete,
                artifacts: collected,
            });
        }
        outputs.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
        no_work.sort_by(|left, right| left.label.as_bytes().cmp(right.label.as_bytes()));
        Ok(OutputAccount {
            targets: outputs,
            no_work,
            ended: self.ended,
            gaps: self
                .gaps
                .iter()
                .filter(|gap| !config.is_foreign(gap.label.as_deref(), gap.aspect.as_deref()))
                .cloned()
                .collect(),
            problem: self
                .tail
                .as_ref()
                .map(|(line, reason)| format!("line {line}: {reason}")),
        })
    }
}

fn mentions_group(output_groups: Option<&Value>, group: &str) -> bool {
    output_groups
        .and_then(Value::as_array)
        .is_some_and(|groups| {
            groups.iter().any(|entry| {
                entry
                    .as_object()
                    .and_then(|fields| fields.get("name"))
                    .and_then(Value::as_str)
                    == Some(group)
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArtifactReader, CollectorConfig};
    use core::cell::Cell;
    use std::collections::HashMap;
    use std::fs;
    use std::io;
    use std::io::BufReader;
    use std::io::Cursor;
    use std::io::ErrorKind;
    use std::io::Read;
    use std::path::{Path, PathBuf};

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

    fn config() -> CollectorConfig {
        CollectorConfig::new("dx_results").expect("group")
    }

    fn named_set(id: &str, uris: &[String]) -> String {
        let files: Vec<String> = uris
            .iter()
            .map(|uri| format!(r#"{{"name": "result.pb", "uri": "{uri}"}}"#))
            .collect();
        format!(
            r#"{{"id": {{"namedSetOfFiles": {{"id": "{id}"}}}}, "namedSetOfFiles": {{"files": [{}]}}}}"#,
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
            .map(|name| format!(r#"{{"id": "{name}"}}"#))
            .collect();
        format!(r#"{{"name": "{name}", "fileSets": [{}]}}"#, refs.join(","))
    }

    fn out_uri(rel: &str) -> String {
        let root = if cfg!(windows) { "C:/out" } else { "out" };
        format!("file:///{root}/{rel}")
    }

    fn out_path(rel: &str) -> PathBuf {
        let root = if cfg!(windows) { r"C:\out" } else { "/out" };
        let mut path = PathBuf::from(root);
        for part in rel.split('/').filter(|part| !part.is_empty()) {
            path.push(part);
        }
        path
    }

    #[test]
    fn foreign_aspects_drop_their_outputs_and_gaps_but_keep_the_rest() {
        let aspect_event = |aspect: &str, success: bool| {
            format!(
                r#"{{"id": {{"targetCompleted": {{"label": "//a:x", "aspect": "{aspect}"}}}}, "completed": {{"success": {success}, "outputGroup": []}}}}"#
            )
        };
        let stream = [
            aspect_event(r#"@@rules_dx+//q:f.bzl%real_lint_aspect[unsafe_fixes=\"false\"]"#, false),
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
            labels: BTreeSet::new(),
        };
        let account = collect_account(
            Cursor::new(stream.clone()),
            &config().without(foreign),
            &artifacts,
            None,
        )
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
        let all = collect_account(Cursor::new(stream), &config(), &artifacts, None).expect("all");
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
            aspects: BTreeSet::new(),
            labels: ["//a:x".to_owned()].into(),
        };
        let account = collect_account(
            Cursor::new(stream),
            &config().without(foreign),
            &artifacts,
            None,
        )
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
    fn target_keys_name_main_repo_targets_only() {
        assert_eq!(crate::target_key("//a/b").as_deref(), Some("//a/b:b"));
        assert_eq!(crate::target_key("@@//a:x").as_deref(), Some("//a:x"));
        for pattern in [
            "//a/...",
            "//a:all",
            "//a:*",
            "//...",
            "@@rules_dx+//a:x",
            ":x",
        ] {
            assert_eq!(crate::target_key(pattern), None, "{pattern}");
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
                line: 3,
                reason: "invalid JSON: boom".to_owned(),
            }
            .to_string(),
            "malformed event at line 3: invalid JSON: boom"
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
                id: "1".to_owned(),
                line: 2,
            }
            .to_string(),
            "missing named set \"1\" referenced at line 2"
        );
        assert_eq!(
            BepError::UnreadableArtifact {
                path: "/tmp/a".to_owned(),
                message: "boom".to_owned(),
            }
            .to_string(),
            "unreadable artifact \"/tmp/a\": boom"
        );
        for err in [
            BepError::EmptyOutputGroup,
            BepError::MalformedEvent {
                line: 1,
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
        let err = collect_account(BufReader::new(FailRead), &config(), &artifacts, None)
            .expect_err("unreadable line");
        assert!(matches!(
            err,
            BepError::MalformedEvent { line: _, reason: _ }
        ));
    }

    fn one_target_stream() -> String {
        [
            r#"{"id": {"namedSetOfFiles": {"id": "1"}}}"#.to_owned(),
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
    fn account_keeps_targets_before_a_cut_off_last_line() {
        let stream = format!("{}\n{}", one_target_stream(), r#"{"id":{"targetCo"#);
        let account = collect_account(Cursor::new(stream), &config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        assert_eq!(account.targets[0].label, "//q:a");
        let problem = account.problem.expect("problem");
        assert!(problem.starts_with("line 3: invalid JSON"), "{problem}");
        assert!(!account.ended);
    }

    #[test]
    fn account_keeps_targets_before_a_cut_off_utf8_tail() {
        let mut stream = one_target_stream().into_bytes();
        stream.extend_from_slice(b"\n{\"id\":\"\xE2");
        let account = collect_account(Cursor::new(stream), &config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        let problem = account.problem.expect("problem");
        assert!(
            problem.starts_with("line 3: unreadable stream line"),
            "{problem}"
        );
    }

    #[test]
    fn account_skips_a_bad_line_mid_stream_and_reports_it() {
        let stream = format!("not json\n{}", one_target_stream());
        let account = collect_account(Cursor::new(stream), &config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        let problem = account.problem.expect("problem");
        assert!(problem.starts_with("line 1: invalid JSON"), "{problem}");
    }

    #[test]
    fn account_skips_a_blank_line_mid_stream() {
        let stream = format!("\n{}", one_target_stream());
        let account = collect_account(Cursor::new(stream), &config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        assert_eq!(account.problem, None);
    }

    #[test]
    fn an_incomplete_group_marks_the_target_incomplete() {
        let group = r#"{"name": "dx_results", "incomplete": true, "fileSets": [{"id": "1"}]}"#;
        let stream = [
            r#"{"id": {"namedSetOfFiles": {"id": "1"}}}"#.to_owned(),
            completed("//q:a", true, group),
        ]
        .join("\n");
        let account = collect_account(Cursor::new(stream), &config(), &no_artifacts(), None)
            .expect("account");
        assert!(account.targets[0].incomplete);
    }

    #[test]
    fn account_without_problem_on_clean_stream() {
        let stream = format!("{}\n\n", one_target_stream());
        let account = collect_account(Cursor::new(stream), &config(), &no_artifacts(), None)
            .expect("account");
        assert_eq!(account.targets.len(), 1);
        assert_eq!(account.problem, None);
    }

    #[test]
    fn named_set_files_must_be_array() {
        let stream =
            r#"{"id": {"namedSetOfFiles": {"id": "1"}}, "namedSetOfFiles": {"files": {}}}"#;
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect_err("object files");
        assert!(matches!(
            err,
            BepError::MalformedEvent { line: _, reason: _ }
        ));
    }

    #[test]
    fn named_set_without_files_resolves_empty() {
        let stream = [
            r#"{"id": {"namedSetOfFiles": {"id": "1"}}}"#.to_owned(),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let err = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect_err("missing child");
        assert_eq!(
            err,
            BepError::MissingNamedSet {
                id: "9".to_owned(),
                line: 1,
            }
        );
    }

    #[test]
    fn child_set_without_id_fails() {
        let parent = r#"{"files": [], "fileSets": [{}]}"#;
        let stream = modern_set("1", parent);
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect_err("child id");
        assert!(matches!(
            err,
            BepError::MalformedEvent { line: _, reason: _ }
        ));
    }

    #[test]
    fn non_array_file_sets_fails() {
        let parent = r#"{"files": [], "fileSets": {}}"#;
        let stream = modern_set("1", parent);
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect_err("fileSets");
        assert!(matches!(
            err,
            BepError::MalformedEvent {
                reason,
                line: _
            } if reason.contains("fileSets must be an array")
        ));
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artifacts.len(), 1);
    }

    #[test]
    fn null_completed_events_are_ignored() {
        let stream = [
            r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": null}"#.to_owned(),
            named_set("1", &[out_uri("a.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![9])]),
        };
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn malformed_completed_events_fail() {
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let stream = r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": []}"#;
        assert!(matches!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None),
            Err(BepError::MalformedEvent { line: _, reason: _ })
        ));
        let stream = r#"{"id": {}, "completed": {"success": true}}"#;
        assert!(matches!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None),
            Err(BepError::MalformedEvent { line: _, reason: _ })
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 2);
        for output in &got {
            assert!(!output.success);
            assert_eq!(output.artifacts, Vec::<CollectedArtifact>::new());
        }
    }

    #[test]
    fn malformed_output_groups_fail() {
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let stream = r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": {"success": true, "outputGroup": {}}}"#;
        assert!(matches!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None),
            Err(BepError::MalformedEvent { line: _, reason: _ })
        ));
        let stream = r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": {"success": true, "outputGroup": ["dx_results"]}}"#;
        assert!(matches!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None),
            Err(BepError::MalformedEvent { line: _, reason: _ })
        ));
        let stream = r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": {"success": true, "outputGroup": [{"name": "dx_results", "fileSets": {}}]}}"#;
        assert!(matches!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None),
            Err(BepError::MalformedEvent { line: _, reason: _ })
        ));
        let stream = r#"{"id": {"targetCompleted": {"label": "//q:a"}}, "completed": {"success": true, "outputGroup": [{"name": "dx_results", "fileSets": [{}]}]}}"#;
        assert!(matches!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None),
            Err(BepError::MalformedEvent { line: _, reason: _ })
        ));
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got, Vec::<TargetOutput>::new());
    }

    #[test]
    fn failed_targets_report_without_artifacts() {
        let stream = [completed("//q:a", false, &group_ref("dx_results", &["1"]))].join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert!(!got[0].success);
        assert_eq!(got[0].artifacts, Vec::<CollectedArtifact>::new());
    }

    #[test]
    fn group_without_filesets_reports_no_artifacts() {
        let stream = [completed("//q:a", true, r#"{"name": "dx_results"}"#)].join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got.len(), 1);
        assert!(got[0].success);
        assert_eq!(got[0].artifacts, Vec::<CollectedArtifact>::new());
    }

    #[test]
    fn named_set_file_without_uri_fails() {
        let stream = [
            r#"{"id": {"namedSetOfFiles": {"id": "1"}}, "namedSetOfFiles": {"files": [{}]}}"#
                .to_owned(),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let err = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect_err("uri missing");
        assert!(matches!(
            err,
            BepError::MalformedEvent { line: _, reason: _ }
        ));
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got, Vec::<TargetOutput>::new());
    }

    #[test]
    fn malformed_lines_fail_collection() {
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let account = collect_account(Cursor::new("not json\n"), &config(), &artifacts, None)
            .expect("cut-off tail");
        assert_eq!(account.targets, Vec::<TargetOutput>::new());
        assert!(
            account
                .problem
                .is_some_and(|problem| problem.starts_with("line 1:"))
        );
        let err = collect_account(Cursor::new("[1,2]\n"), &config(), &artifacts, None)
            .expect_err("array");
        assert!(matches!(
            err,
            BepError::MalformedEvent { line: _, reason: _ }
        ));
        let err = collect_account(
            Cursor::new(r#"{"completed": {"success": true}}"#),
            &config(),
            &artifacts,
            None,
        )
        .expect_err("no id");
        assert!(matches!(
            err,
            BepError::MalformedEvent { line: _, reason: _ }
        ));
    }

    #[test]
    fn missing_named_set_fails() {
        let stream = completed("//q:a", true, &group_ref("dx_results", &["ghost"]));
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        assert_eq!(
            collect_account(Cursor::new(stream), &config(), &artifacts, None)
                .expect_err("missing set"),
            BepError::MissingNamedSet {
                id: "ghost".to_owned(),
                line: 1,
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
        let err =
            collect_account(Cursor::new(stream), &config(), &reader, None).expect_err("remote");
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
        assert!(probe.read_artifact(Path::new("/out/a.pb")).is_err());
        assert_eq!(probe.reads.get(), 1);
    }

    #[test]
    fn reports_read_the_filenames_their_uris_name() {
        let dir = tempfile::TempDir::new().expect("scratch");
        let root = dx_path::manifest(dir.path());
        let all = [
            ("a b.pb", "a%20b.pb"),
            ("a%20b.pb", "a%2520b.pb"),
            ("a#b.pb", "a%23b.pb"),
            ("a?b.pb", "a%3Fb.pb"),
        ];
        let names = &all[..if cfg!(windows) { 2 } else { 4 }];
        let mut uris = Vec::new();
        for (name, escaped) in names {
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
        let got = collect_account(Cursor::new(stream), &config(), &FsArtifacts, None)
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
            .map(|(name, _)| {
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
        let dir = tempfile::TempDir::new().expect("scratch");
        let ws = dir.path();
        let mut local = ws.to_path_buf();
        local.push("bazel-out");
        local.push("k8-fastbuild");
        local.push("bin");
        local.push("q/a.pb");
        fs::create_dir_all(local.parent().expect("parent")).expect("dirs");
        fs::write(&local, b"cached-bytes").expect("write");
        let file = r#"{"name": "q/a.pb", "uri": "bytestream://remote.buildbuddy.io/blobs/abc/12", "pathPrefix": ["bazel-out", "k8-fastbuild", "bin"]}"#;
        let stream = [
            format!(
                r#"{{"id": {{"namedSetOfFiles": {{"id": "1"}}}}, "namedSetOfFiles": {{"files": [{file}]}}}}"#
            ),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(local.clone(), b"cached-bytes".to_vec())]),
        };
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, Some(ws))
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
                r#"{{"id": {{"namedSetOfFiles": {{"id": "1"}}}}, "namedSetOfFiles": {{"files": [{file}]}}}}"#
            ),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let dir = tempfile::TempDir::new().expect("scratch");
        let err = collect_account(
            Cursor::new(stream.clone()),
            &config(),
            &artifacts,
            Some(dir.path()),
        )
        .expect_err("nameless bytestream must fail");
        assert!(matches!(err, BepError::UnsupportedUri { uri: _ }));
        let err = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect_err("no workspace");
        assert!(matches!(err, BepError::UnsupportedUri { uri: _ }));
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
        let err =
            collect_account(Cursor::new(stream), &config(), &artifacts, None).expect_err("missing");
        assert!(matches!(
            err,
            BepError::UnreadableArtifact {
                path: _,
                message: _
            }
        ));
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
        let got = collect_account(Cursor::new(stream), &config(), &reader, None)
            .expect("collect")
            .targets;
        assert_eq!(got[0].artifacts.len(), 1);
        assert_eq!(reader.reads.get(), 1);
    }

    #[test]
    fn unknown_events_are_ignored() {
        let stream = [
            r#"{"id": {"progress": {}}, "progress": {"stdout": "noise"}}"#.to_owned(),
            r#"{"id": {"buildFinished": {}}, "finished": {"success": true}}"#.to_owned(),
            named_set("1", &[out_uri("a.pb")]),
            completed("//q:a", true, &group_ref("dx_results", &["1"])),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: HashMap::from([(out_path("a.pb"), vec![9])]),
        };
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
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
        let got = collect_account(Cursor::new(stream), &config(), &artifacts, None)
            .expect("collect")
            .targets;
        assert_eq!(got[0].artifacts[0].bytes, vec![5]);
    }

    #[test]
    fn bytestream_names_and_prefixes_stay_under_the_workspace() {
        let dir = tempfile::TempDir::new().expect("scratch");
        let artifacts = FakeArtifacts {
            files: HashMap::new(),
        };
        let abs = if cfg!(windows) { r"C:\\x.pb" } else { "/x.pb" };
        for (name, prefix) in [
            (abs, r#"["bin"]"#),
            ("../x.pb", r#"["bin"]"#),
            ("a/../../x.pb", r#"["bin"]"#),
            ("x.pb", r#"[".."]"#),
            ("x.pb", r#"["/etc"]"#),
        ] {
            let name = name.replace('\\', "\\\\");
            let file = format!(
                r#"{{"name": "{name}", "uri": "bytestream://r/blobs/a/1", "pathPrefix": {prefix}}}"#
            );
            let stream = [
                format!(
                    r#"{{"id": {{"namedSetOfFiles": {{"id": "1"}}}}, "namedSetOfFiles": {{"files": [{file}]}}}}"#
                ),
                completed("//q:a", true, &group_ref("dx_results", &["1"])),
            ]
            .join("\n");
            let result =
                collect_account(Cursor::new(stream), &config(), &artifacts, Some(dir.path()));
            assert!(
                matches!(result, Err(BepError::MalformedEvent { line: _, reason: _ })),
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
            "not json".to_owned(),
            r#"{"id":{"buildFinished":{}},"lastMessage":true}"#.to_owned(),
        ]
        .join("\n");
        let artifacts = FakeArtifacts {
            files: [
                (out_path("r.pb"), b"r".to_vec()),
                (out_path("s.txt"), b"s".to_vec()),
            ]
            .into(),
        };
        let events = read_output_events(Cursor::new(stream));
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
            assert!(problem.starts_with("line 5: invalid JSON"), "{problem}");
        }
        let links = account(&CollectorConfig::new("dx_links").expect("group"));
        assert_eq!(links.targets, [] as [TargetOutput; 0]);
        assert_eq!(links.no_work[0].label, "//a:x");
        let foreign = crate::Foreign {
            aspects: BTreeSet::new(),
            labels: ["//a:x".to_owned(), "//b:y".to_owned()].into(),
        };
        let none = account(&config().without(foreign));
        assert!(none.targets.is_empty() && none.no_work.is_empty() && none.gaps.is_empty());
    }

    #[test]
    fn one_read_keeps_each_group_s_first_error() {
        let stream = [
            completed("//a:x", true, r#"{"name": "dx_skips", "fileSets": 1}"#),
            completed("//b:y", true, "1"),
            "[1,2]".to_owned(),
        ]
        .join("\n");
        let foreign = crate::Foreign {
            aspects: BTreeSet::new(),
            labels: ["//b:y".to_owned()].into(),
        };
        let events = read_output_events(Cursor::new(stream));
        let malformed = |line: u64, reason: &str| {
            Some(BepError::MalformedEvent {
                line,
                reason: reason.to_owned(),
            })
        };
        let first_error =
            |config: &CollectorConfig| events.account(config, &no_artifacts(), None).err();
        assert_eq!(
            first_error(&config()),
            malformed(2, "output group must be an object")
        );
        assert_eq!(
            first_error(&config().without(foreign.clone())),
            malformed(3, "event must be a JSON object")
        );
        assert_eq!(
            first_error(
                &CollectorConfig::new("dx_skips")
                    .expect("group")
                    .without(foreign)
            ),
            malformed(1, "fileSets must be an array")
        );
    }
}
