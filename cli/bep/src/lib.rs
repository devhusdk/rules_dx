extern crate alloc;
pub mod evidence;
pub mod failures;
pub mod ledger;
pub mod log_tail;
pub mod metrics;
pub mod outputs;
pub mod root_causes;
pub mod shards;
pub mod test_outputs;
use std::fs::File;
use std::io;
use std::io::BufReader;
use std::io::ErrorKind;
use std::io::Read as _;
use std::path::Component;

use build_event_stream_proto::build_event_stream as proto;
use build_event_stream_proto::duration_proto::google::protobuf::Duration;
use prost::Message as _;
use prost::encoding::{WireType, decode_key, decode_varint};
use proto::{BuildEvent, build_event, build_event_id};

pub use evidence::{
    AnalysisLoss, FailedAction, FailureEvidence, LoadError, ServerLoss, SourcePlace,
    collect_failure_evidence,
};
pub use failures::{
    BuildFailure, BuildFailures, FailedTargetKind, FailureStage, StderrRef, collect_build_failures,
};
pub use ledger::{EventGap, EventLedger};
pub use log_tail::log_tail;
pub use metrics::{
    ActionSummary, BuildTotals, MnemonicTime, RunMetrics, collect_action_summary, collect_bes_url,
    collect_build_totals, collect_bytes_received, collect_run_metrics,
};
pub use outputs::{OutputAccount, OutputEvents, TestTally, read_output_events};
pub use root_causes::{RootCause, UnbuiltTarget, collect_root_causes};
pub use test_outputs::{
    TestEventScan, TestEvents, TestResultFile, TestResultRecord, TestSummaryRecord, UnbuiltTest,
    collect_test_events, configured_test, finished_test,
};

use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::label::{Label, Repo};
use failures::FailureScan;
use metrics::MetricsScan;
use outputs::OutputScan;
use std::io::BufRead;
use std::path::{Path, PathBuf};

const ABORTED_FIELD: u32 = 4;
const ID_FIELD: u32 = 1;
const MAX_VARINT_BYTES: usize = 10;

#[must_use]
#[inline]
pub fn configured_target(event: &BuildEvent) -> Option<(&str, &str)> {
    let Some(build_event_id::Id::TargetConfigured(id)) = event.id.as_ref()?.id.as_ref() else {
        return None;
    };
    let Some(build_event::Payload::Configured(configured)) = event.payload.as_ref() else {
        return None;
    };
    Some((&id.label, &configured.target_kind))
}

#[must_use]
#[inline]
pub fn built_target(event: &BuildEvent) -> Option<&str> {
    let Some(build_event_id::Id::TargetCompleted(id)) = event.id.as_ref()?.id.as_ref() else {
        return None;
    };
    let Some(build_event::Payload::Completed(completed)) = event.payload.as_ref() else {
        return None;
    };
    completed.success.then_some(&id.label)
}

pub trait ArtifactReader {
    fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>>;
}

#[derive(Debug, Clone, Copy)]
pub struct FsArtifacts;

impl ArtifactReader for FsArtifacts {
    #[inline]
    fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectorConfig {
    foreign: Foreign,
    output_group: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Foreign {
    pub aspects: BTreeSet<String>,
    pub labels: BTreeSet<String>,
    pub owners: BTreeMap<String, String>,
    pub unbuilt_tests: BTreeSet<String>,
}

impl Foreign {
    #[must_use]
    #[inline]
    pub fn covers(&self, label: Option<&str>, aspect: Option<&str>) -> bool {
        aspect.is_some_and(|name| self.aspects.contains(aspect_key(name)))
            || label.and_then(target_key).is_some_and(|key| {
                self.labels.contains(&key)
                    || (aspect.is_none() && self.unbuilt_tests.contains(&key))
            })
    }

    #[must_use]
    #[inline]
    pub fn covers_target(&self, label: Option<&str>) -> bool {
        label
            .and_then(target_key)
            .is_some_and(|key| self.labels.contains(&key))
    }

    #[must_use]
    #[inline]
    pub fn owner_of<'found>(&'found self, label: &'found str) -> &'found str {
        target_key(label)
            .and_then(|key| self.owners.get(&key))
            .map_or(label, String::as_str)
    }
}

impl CollectorConfig {
    #[must_use]
    #[inline]
    pub fn is_foreign(&self, label: Option<&str>, aspect: Option<&str>) -> bool {
        self.foreign.covers(label, aspect)
    }

    pub(crate) fn owner_of<'found>(&'found self, label: &'found str) -> &'found str {
        self.foreign.owner_of(label)
    }

    #[inline]
    pub fn new(output_group: &str) -> Result<Self, BepError> {
        if output_group.is_empty() {
            return Err(BepError::EmptyOutputGroup);
        }
        Ok(Self {
            foreign: Foreign::default(),
            output_group: output_group.to_owned(),
        })
    }

    #[must_use]
    #[inline]
    pub fn output_group(&self) -> &str {
        &self.output_group
    }

    #[must_use]
    #[inline]
    pub fn without(mut self, foreign: Foreign) -> Self {
        self.foreign = foreign;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedArtifact {
    pub bytes: Vec<u8>,
    pub exec_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetOutput {
    pub artifacts: Vec<CollectedArtifact>,
    pub aspect: Option<String>,
    pub configuration: Option<String>,
    pub declared: bool,
    pub incomplete: bool,
    pub label: String,
    pub success: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BepError {
    #[error("unsupported artifact URI: {0}")]
    BadFileUri(dx_uri::UriError),
    #[error("frame length at byte {offset} is not a varint")]
    BadFrameLength { offset: usize },
    #[error("empty output group: want a non-empty output group name")]
    EmptyOutputGroup,
    #[error("malformed event {event}: {reason}")]
    MalformedEvent { event: u64, reason: String },
    #[error("missing named set {id:?} referenced by event {event}")]
    MissingNamedSet { event: u64, id: String },
    #[error(
        "missing test output {name:?} for {label} (run {run}, shard {shard}, attempt {attempt}): {reason}"
    )]
    MissingTestOutput {
        attempt: u32,
        label: String,
        name: String,
        reason: String,
        run: u32,
        shard: u32,
    },
    #[error("non-UTF-8 artifact path {path}: want a UTF-8 exec path")]
    NonUtf8ArtifactPath { path: String },
    #[error("unreadable artifact {path}: {message}")]
    UnreadableArtifact { message: String, path: String },
    #[error("unsupported artifact URI {uri:?}: want a local file:// URI")]
    UnsupportedUri { uri: String },
}

pub(crate) struct Events<R: BufRead> {
    frame: Vec<u8>,
    number: u64,
    reader: R,
    stopped: bool,
    pub(crate) tail: Option<(u64, String)>,
}

impl<R: BufRead> Events<R> {
    fn cut(&mut self, number: u64, reason: String) {
        self.stopped = true;
        self.note(number, reason);
    }

    pub(crate) fn frame(&self) -> &[u8] {
        &self.frame
    }

    pub(crate) const fn new(reader: R) -> Self {
        Self {
            frame: Vec::new(),
            number: 0,
            reader,
            stopped: false,
            tail: None,
        }
    }

    pub(crate) fn next_event(&mut self) -> Result<Option<(u64, BuildEvent)>, BepError> {
        while let Some(number) = self.next_frame()? {
            match BuildEvent::decode(self.frame.as_slice()) {
                Ok(event) => return Ok(Some((number, event))),
                Err(error) => self.note(number, format!("undecodable event: {error}")),
            }
        }
        Ok(None)
    }

    pub(crate) fn next_frame(&mut self) -> Result<Option<u64>, BepError> {
        if self.stopped {
            return Ok(None);
        }
        let number = self.number.saturating_add(1);
        self.number = number;
        let unreadable = |error: io::Error| BepError::MalformedEvent {
            event: number,
            reason: format!("unreadable stream: {error}"),
        };
        let length = match read_length(&mut self.reader).map_err(unreadable)? {
            Length::End => {
                self.stopped = true;
                return Ok(None);
            }
            Length::Cut(reason) => {
                self.cut(number, reason.to_owned());
                return Ok(None);
            }
            Length::Bytes(length) => length,
        };
        self.frame.clear();
        let _read = (&mut self.reader)
            .take(length)
            .read_to_end(&mut self.frame)
            .map_err(unreadable)?;
        let have = u64::try_from(self.frame.len()).unwrap_or(u64::MAX);
        if have < length {
            self.cut(number, format!("cut off after {have} of {length} bytes"));
            return Ok(None);
        }
        Ok(Some(number))
    }

    pub(crate) fn tail_problem(&self) -> Option<String> {
        self.tail
            .as_ref()
            .map(|(event, reason)| format!("event {event}: {reason}"))
    }

    fn note(&mut self, number: u64, reason: String) {
        if self.tail.is_none() {
            self.tail = Some((number, reason));
        }
    }
}

enum Length {
    Bytes(u64),
    Cut(&'static str),
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputLocations {
    execution_root: Option<PathBuf>,
    output_path: Option<PathBuf>,
    testlogs: Option<PathBuf>,
    workspace: PathBuf,
}

impl OutputLocations {
    #[inline]
    pub fn apply_bazel_info(&mut self, output: &[u8]) {
        let text = String::from_utf8_lossy(output);
        for line in text.lines() {
            let Some((key, value)) = line.split_once(": ") else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            match key {
                "bazel-testlogs" => self.testlogs = Some(PathBuf::from(value)),
                "execution_root" => self.execution_root = Some(PathBuf::from(value)),
                "output_path" => self.output_path = Some(PathBuf::from(value)),
                _ => {}
            }
        }
    }

    fn config_testlogs_root(&self, mnemonic: &str) -> PathBuf {
        let base = self.output_path.as_ref().map_or_else(
            || dx_path::without_verbatim(&self.workspace).join("bazel-out"),
            PathBuf::clone,
        );
        base.join(mnemonic).join("testlogs")
    }

    #[must_use]
    #[inline]
    pub fn new(workspace: &Path) -> Self {
        Self {
            execution_root: None,
            output_path: None,
            testlogs: None,
            workspace: workspace.to_path_buf(),
        }
    }

    pub(crate) fn prefix_testlogs_root(&self, prefix: &[String]) -> Option<PathBuf> {
        if prefix.is_empty() || !prefix.iter().all(|part| is_path_segment(part)) {
            return None;
        }
        let mut root = self.execution_root.clone()?;
        root.extend(prefix);
        Some(root)
    }

    fn testlogs_root(&self) -> PathBuf {
        self.testlogs.as_ref().map_or_else(
            || dx_path::without_verbatim(&self.workspace).join("bazel-testlogs"),
            PathBuf::clone,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestOutputIdentity {
    pub attempt: u32,
    pub attempt_total: u32,
    pub run: u32,
    pub run_total: u32,
    pub shard: u32,
    pub shard_total: u32,
}

fn read_length<R>(reader: &mut R) -> io::Result<Length>
where
    R: BufRead,
{
    let mut value = 0u64;
    for shift in (0u32..64u32).step_by(7) {
        let next = loop {
            match reader.fill_buf() {
                Ok(buffer) => break buffer.first().copied(),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        };
        let Some(byte) = next else {
            return Ok(if shift == 0 {
                Length::End
            } else {
                Length::Cut("cut off inside the frame length")
            });
        };
        reader.consume(1);
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(Length::Bytes(value));
        }
    }
    Ok(Length::Cut("frame length is not a varint"))
}

pub(crate) fn id_tag(frame: &[u8]) -> Option<u32> {
    let mut id = field_body(frame, ID_FIELD)?;
    decode_key(&mut id).ok().map(|(tag, _)| tag)
}

pub(crate) fn is_aborted(frame: &[u8]) -> bool {
    field_body(frame, ABORTED_FIELD).is_some()
}

fn field_body(mut frame: &[u8], wanted: u32) -> Option<&[u8]> {
    while !frame.is_empty() {
        let (field, wire) = decode_key(&mut frame).ok()?;
        let skip = match wire {
            WireType::Varint => {
                let _value = decode_varint(&mut frame).ok()?;
                continue;
            }
            WireType::SixtyFourBit => 8,
            WireType::ThirtyTwoBit => 4,
            WireType::LengthDelimited => usize::try_from(decode_varint(&mut frame).ok()?).ok()?,
            WireType::StartGroup | WireType::EndGroup => return None,
        };
        let (body, rest) = frame.split_at_checked(skip)?;
        if field == wanted && wire == WireType::LengthDelimited {
            return Some(body);
        }
        frame = rest;
    }
    None
}

pub(crate) fn kind_tag(kind: &build_event_id::Id) -> Option<u32> {
    let mut encoded = Vec::new();
    kind.encode(&mut encoded);
    decode_key(&mut encoded.as_slice()).ok().map(|(tag, _)| tag)
}

#[inline]
pub fn complete_events(stream: &[u8], from: usize) -> Result<(Vec<BuildEvent>, usize), BepError> {
    let mut events = Vec::new();
    let mut end = from;
    loop {
        let start = stream.get(end..).unwrap_or_default();
        let mut rest = start;
        let Ok(length) = decode_varint(&mut rest) else {
            if start.len() >= MAX_VARINT_BYTES {
                return Err(BepError::BadFrameLength { offset: end });
            }
            break;
        };
        let Some(body) = usize::try_from(length)
            .ok()
            .and_then(|size| rest.get(..size))
        else {
            break;
        };
        if let Ok(event) = BuildEvent::decode(body) {
            events.push(event);
        }
        end = end
            .saturating_add(start.len().saturating_sub(rest.len()))
            .saturating_add(body.len());
    }
    Ok((events, end))
}

#[must_use]
#[inline]
pub const fn kind_name(kind: &build_event_id::Id) -> &'static str {
    use build_event_id::Id;
    match *kind {
        Id::Unknown(_) => "unknown",
        Id::Progress(_) => "progress",
        Id::Started(_) => "started",
        Id::UnstructuredCommandLine(_) => "unstructuredCommandLine",
        Id::StructuredCommandLine(_) => "structuredCommandLine",
        Id::WorkspaceStatus(_) => "workspaceStatus",
        Id::OptionsParsed(_) => "optionsParsed",
        Id::Fetch(_) => "fetch",
        Id::Configuration(_) => "configuration",
        Id::TargetConfigured(_) => "targetConfigured",
        Id::Pattern(_) => "pattern",
        Id::PatternSkipped(_) => "patternSkipped",
        Id::NamedSet(_) => "namedSet",
        Id::TargetCompleted(_) => "targetCompleted",
        Id::ActionCompleted(_) => "actionCompleted",
        Id::UnconfiguredLabel(_) => "unconfiguredLabel",
        Id::ConfiguredLabel(_) => "configuredLabel",
        Id::TestResult(_) => "testResult",
        Id::TestProgress(_) => "testProgress",
        Id::TestSummary(_) => "testSummary",
        Id::TargetSummary(_) => "targetSummary",
        Id::BuildFinished(_) => "buildFinished",
        Id::BuildToolLogs(_) => "buildToolLogs",
        Id::BuildMetrics(_) => "buildMetrics",
        Id::Workspace(_) => "workspace",
        Id::BuildMetadata(_) => "buildMetadata",
        Id::ConvenienceSymlinksIdentified(_) => "convenienceSymlinksIdentified",
        Id::ExecRequest(_) => "execRequest",
        Id::SkyvalueUploaded(_) => "skyvalueUploaded",
        Id::Package(_) => "package",
    }
}

#[inline]
pub fn for_each_event<R, V>(reader: R, mut visit: V) -> Result<(), BepError>
where
    R: BufRead,
    V: FnMut(BuildEvent),
{
    let mut events = Events::new(reader);
    while let Some((_, event)) = events.next_event()? {
        visit(event);
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct BuildEvents {
    pub failures: BuildFailures,
    pub metrics: RunMetrics,
    pub outputs: OutputEvents,
}

#[must_use]
#[inline]
pub fn read_build_events<R>(reader: R) -> BuildEvents
where
    R: BufRead,
{
    let mut failures = FailureScan::default();
    let mut metrics = MetricsScan::default();
    let mut outputs = OutputScan::default();
    let mut stream = Events::new(reader);
    let mut problem = None;
    loop {
        match stream.next_event() {
            Ok(Some((number, event))) => {
                failures.observe(&event);
                metrics.observe(&event);
                let _reading = outputs.observe(event, number);
            }
            Ok(None) => break,
            Err(error) => {
                problem = Some(error.to_string());
                outputs.fail(error);
                break;
            }
        }
    }
    BuildEvents {
        failures: failures.finish(problem.or_else(|| stream.tail_problem())),
        metrics: metrics.finish(),
        outputs: outputs.finish(stream.tail),
    }
}

pub(crate) fn visit_kinds<R, V>(
    reader: R,
    kinds: &[build_event_id::Id],
    visit: V,
) -> Result<(), BepError>
where
    R: BufRead,
    V: FnMut(BuildEvent) -> bool,
{
    visit_kinds_or_aborted(reader, kinds, &[], visit)
}

pub(crate) fn visit_kinds_or_aborted<R, V>(
    reader: R,
    kinds: &[build_event_id::Id],
    aborted_kinds: &[build_event_id::Id],
    mut visit: V,
) -> Result<(), BepError>
where
    R: BufRead,
    V: FnMut(BuildEvent) -> bool,
{
    let tags: Vec<u32> = kinds.iter().filter_map(kind_tag).collect();
    let aborted_tags: Vec<u32> = aborted_kinds.iter().filter_map(kind_tag).collect();
    let mut events = Events::new(reader);
    while events.next_frame()?.is_some() {
        let wanted = id_tag(events.frame()).is_some_and(|tag| {
            tags.contains(&tag) || (aborted_tags.contains(&tag) && is_aborted(events.frame()))
        });
        if !wanted {
            continue;
        }
        if let Ok(event) = BuildEvent::decode(events.frame())
            && visit(event)
        {
            break;
        }
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn target_key(label: &str) -> Option<String> {
    let parsed = Label::parse(label).filter(|parsed| !parsed.relative)?;
    let main = matches!(
        parsed.repo,
        Repo::Local | Repo::Canonical("") | Repo::Apparent("")
    );
    let pattern = parsed.package.split('/').any(|part| part == "...")
        || matches!(parsed.name, "all" | "*" | "all-targets" | "...");
    (main && !pattern && label.contains("//"))
        .then(|| format!("//{}:{}", parsed.package, parsed.name))
}

#[must_use]
#[inline]
pub fn aspect_key(aspect: &str) -> &str {
    let named = aspect.split_once("//").map_or(aspect, |(_, rest)| rest);
    named.split_once('[').map_or(named, |(name, _)| name)
}

pub(crate) fn duration_ms(value: Option<&Duration>) -> u64 {
    value.map_or(0, |time| {
        let millis = count(i64::from(time.nanos))
            .checked_div(1_000_000)
            .unwrap_or(0);
        count(time.seconds)
            .saturating_mul(1000)
            .saturating_add(millis)
    })
}

pub(crate) fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub(crate) fn malformed(event: u64, path: &str, detail: &str) -> BepError {
    BepError::MalformedEvent {
        event,
        reason: format!("{path}: {detail}"),
    }
}

fn started_event(path: &Path) -> io::Result<Option<BuildEvent>> {
    let reader = BufReader::new(File::open(path)?);
    let mut found = None;
    visit_kinds(
        reader,
        &[build_event_id::Id::Started(
            build_event_id::BuildStartedId {},
        )],
        |event| {
            found = Some(event);
            true
        },
    )
    .map_err(io::Error::other)?;
    Ok(found)
}

#[inline]
pub fn progress_stderr<R: BufRead>(reader: R) -> Result<String, BepError> {
    let mut stderr = String::new();
    visit_kinds(
        reader,
        &[build_event_id::Id::Progress(
            build_event_id::ProgressId::default(),
        )],
        |event| {
            if let Some(build_event::Payload::Progress(progress)) = event.payload {
                stderr.push_str(&progress.stderr);
            }
            false
        },
    )?;
    Ok(stderr)
}

#[inline]
pub fn stream_build_tool_version(path: &Path) -> io::Result<Option<String>> {
    Ok(started_event(path)?.and_then(|event| match event.payload {
        Some(build_event::Payload::Started(started)) if !started.build_tool_version.is_empty() => {
            Some(started.build_tool_version)
        }
        _ => None,
    }))
}

pub(crate) fn is_plain_relative(value: &str) -> bool {
    !value.is_empty()
        && Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

pub(crate) fn file_uri_to_path(uri: &str) -> Result<PathBuf, BepError> {
    dx_uri::uri_to_path(uri).map_err(BepError::BadFileUri)
}

#[must_use]
#[inline]
pub fn is_bytestream_uri(uri: &str) -> bool {
    uri.starts_with("bytestream://")
}

#[must_use]
#[inline]
pub fn local_path_for_bep_file(workspace: &Path, path_prefix: &[String], name: &str) -> PathBuf {
    let mut path = dx_path::without_verbatim(workspace);
    for part in path_prefix {
        path.push(part);
    }
    path.push(name);
    path
}

fn test_output_segments(name: &str) -> Vec<String> {
    match name {
        "test.lcov" => return vec!["coverage.dat".to_owned()],
        "test.stderr" => return vec!["test.err".to_owned()],
        _ => {}
    }
    if let Some(file) = name.strip_prefix("test.outputs__") {
        return vec!["test.outputs".to_owned(), file.to_owned()];
    }
    if let Some(file) = name.strip_prefix("test.outputs_manifest__") {
        return vec!["test.outputs_manifest".to_owned(), file.to_owned()];
    }
    vec![name.to_owned()]
}

fn testlogs_label_parts(label: &str) -> Option<(Option<&str>, &str, &str)> {
    let parsed = Label::parse(label).filter(|parsed| !parsed.relative)?;
    let repo = match parsed.repo {
        Repo::Local => None,
        Repo::Canonical(repo) => Some(repo).filter(|name| !name.is_empty()),
        Repo::Apparent(repo) => Some(repo),
    };
    Some((repo, parsed.package, parsed.name))
}

fn missing_test_output(
    label: &str,
    name: &str,
    identity: TestOutputIdentity,
    reason: &str,
) -> BepError {
    BepError::MissingTestOutput {
        attempt: identity.attempt,
        label: label.to_owned(),
        name: name.to_owned(),
        reason: reason.to_owned(),
        run: identity.run,
        shard: identity.shard,
    }
}

fn is_path_segment(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['/', '\\', '\0'])
}

#[inline]
pub fn testlog_path(
    locations: &OutputLocations,
    mnemonic: Option<&str>,
    label: &str,
    name: &str,
    identity: TestOutputIdentity,
) -> Result<PathBuf, BepError> {
    let root = mnemonic
        .filter(|segment| is_path_segment(segment))
        .map_or_else(
            || locations.testlogs_root(),
            |segment| locations.config_testlogs_root(segment),
        );
    testlog_path_under(root, label, name, identity, false)
}

pub(crate) fn prefix_names_repo(prefix: &[String], label: &str) -> bool {
    match (testlogs_label_parts(label), prefix.last()) {
        (Some((Some(repo), _, _)), Some(last)) => last == repo,
        _ => false,
    }
}

pub(crate) fn testlog_path_under(
    root: PathBuf,
    label: &str,
    name: &str,
    identity: TestOutputIdentity,
    root_names_repo: bool,
) -> Result<PathBuf, BepError> {
    let (repo, package, target) = testlogs_label_parts(label).ok_or_else(|| {
        missing_test_output(
            label,
            name,
            identity,
            "label does not address a testlogs directory",
        )
    })?;
    if !package.split('/').all(is_path_segment) && !package.is_empty()
        || !is_plain_relative(target)
        || repo.is_some_and(|owner| !is_path_segment(owner))
    {
        return Err(missing_test_output(
            label,
            name,
            identity,
            "label does not name a path under the testlogs directory",
        ));
    }
    let mut path = root;
    if let (Some(owner), false) = (repo, root_names_repo) {
        path.push("external");
        path.push(owner);
    }
    if !package.is_empty() {
        path.push(package);
    }
    path.push(target);
    let mut dirs = Vec::new();
    if identity.shard_total > 1 {
        dirs.push(format!(
            "shard_{}_of_{}",
            identity.shard, identity.shard_total
        ));
    }
    if identity.run_total > 1 {
        dirs.push(format!("run_{}_of_{}", identity.run, identity.run_total));
    }
    if !dirs.is_empty() {
        path.push(dirs.join("_"));
    }
    let mut segments = test_output_segments(name);
    if let Some(bad) = segments.iter().find(|segment| !is_path_segment(segment)) {
        return Err(missing_test_output(
            label,
            name,
            identity,
            &format!("test output path segment `{bad}` is not a plain name"),
        ));
    }
    if identity.attempt < identity.attempt_total {
        path.push("test_attempts");
        if let Some(first) = segments.first_mut() {
            *first = first.replacen("test", &format!("attempt_{}", identity.attempt), 1);
        }
    }
    path.extend(segments);
    Ok(path)
}

#[cfg(test)]
pub(crate) mod fixture {
    use std::io::Cursor;

    use prost::Message as _;

    use super::proto::BuildEvent;

    pub(crate) fn event(json: &str) -> BuildEvent {
        let frame = dx_bep_testing::encode_event(&serde_json::from_str(json).expect("json"))
            .expect("encode");
        BuildEvent::decode_length_delimited(frame.as_slice()).expect("decode")
    }

    pub(crate) fn stream(json: &str) -> Cursor<Vec<u8>> {
        Cursor::new(dx_bep_testing::encode_stream(json).expect("encode"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shards::non_shard_artifact_paths;
    use core::iter;
    use dx_path::host::Os;
    use dx_test_scratch::non_utf8_name;
    use std::fs;

    const IDENTITY: TestOutputIdentity = TestOutputIdentity {
        run: 1,
        shard: 1,
        attempt: 1,
        run_total: 1,
        shard_total: 1,
        attempt_total: 1,
    };

    fn encoded(json: &str) -> Vec<u8> {
        fixture::stream(json).into_inner()
    }

    fn version_in(bytes: &[u8]) -> Option<String> {
        let dir = dx_test_scratch::tempdir("dx-bep-");
        let path = dir.path().join("bep.bin");
        fs::write(&path, bytes).expect("write");
        stream_build_tool_version(&path).expect("read")
    }

    #[test]
    fn build_tool_version_comes_only_from_a_whole_started_event() {
        let missing = stream_build_tool_version(Path::new("/nonexistent/dx/bep.bin")).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
        assert_eq!(version_in(b""), None);
        let aborted = encoded(r#"{"id":{"started":{}},"aborted":{"reason":"INTERNAL"}}"#);
        assert_eq!(version_in(&aborted), None);
        let started = encoded(r#"{"id":{"started":{}},"started":{"buildToolVersion":"9.0.0"}}"#);
        assert_eq!(version_in(&started).as_deref(), Some("9.0.0"));
        let cut = started.get(..started.len() - 1).expect("cut");
        assert_eq!(version_in(cut), None);
        let mut after_progress = encoded(r#"{"id":{"progress":{}},"progress":{}}"#);
        after_progress.extend(started);
        assert_eq!(version_in(&after_progress).as_deref(), Some("9.0.0"));
    }

    #[test]
    fn non_shard_artifact_paths_skip_shard_files() {
        let artifact = |name: &str| CollectedArtifact {
            exec_path: PathBuf::from(name),
            bytes: Vec::new(),
        };
        let output = TargetOutput {
            label: "//a:t".to_owned(),
            aspect: None,
            configuration: None,
            success: true,
            declared: true,
            incomplete: false,
            artifacts: vec![artifact("out/a.shard.pb"), artifact("out/b.pb")],
        };
        assert_eq!(
            non_shard_artifact_paths(&[output], ".shard.pb").unwrap(),
            ["out/b.pb"]
        );
    }

    #[test]
    fn non_shard_artifact_paths_report_each_path_once() {
        let artifact = |name: &str| CollectedArtifact {
            exec_path: PathBuf::from(name),
            bytes: Vec::new(),
        };
        let output = |aspect: Option<&str>, names: &[&str]| TargetOutput {
            label: "//a:t".to_owned(),
            aspect: aspect.map(str::to_owned),
            configuration: None,
            success: true,
            declared: true,
            incomplete: false,
            artifacts: names.iter().map(|name| artifact(name)).collect(),
        };
        let outputs = [
            output(None, &["out/lib.rs", "out/b.pb"]),
            output(
                Some("core/env/private:plan.bzl%dx_env_plan_aspect"),
                &["out/lib.rs"],
            ),
        ];
        assert_eq!(
            non_shard_artifact_paths(&outputs, ".shard.pb").unwrap(),
            ["out/lib.rs", "out/b.pb"]
        );
    }

    #[test]
    fn non_shard_artifact_paths_use_forward_slashes_on_every_host() {
        let output = TargetOutput {
            label: "//a:t".to_owned(),
            aspect: None,
            configuration: None,
            success: true,
            declared: true,
            incomplete: false,
            artifacts: vec![CollectedArtifact {
                exec_path: ["out", "client", "api.py"].iter().collect(),
                bytes: Vec::new(),
            }],
        };
        assert_eq!(
            non_shard_artifact_paths(&[output], ".shard.pb").unwrap(),
            ["out/client/api.py"]
        );
    }

    #[test]
    fn non_shard_artifact_paths_reject_non_utf8_paths_by_name() {
        let output = TargetOutput {
            label: "//a:t".to_owned(),
            aspect: None,
            configuration: None,
            success: true,
            declared: true,
            incomplete: false,
            artifacts: vec![CollectedArtifact {
                exec_path: PathBuf::from(non_utf8_name("out/", "/lib.rs")),
                bytes: Vec::new(),
            }],
        };
        let error = non_shard_artifact_paths(&[output], ".shard.pb").unwrap_err();
        assert_eq!(
            error,
            BepError::NonUtf8ArtifactPath {
                path: "out/\u{fffd}/lib.rs".to_owned(),
            }
        );
        assert!(error.to_string().contains("out/\u{fffd}/lib.rs"));
    }

    #[test]
    fn build_tool_version_skips_undecodable_events_and_an_unset_version() {
        let mut undecodable_first = vec![0x02, 0xff, 0xfe];
        undecodable_first.extend(encoded(
            r#"{"id":{"started":{}},"started":{"buildToolVersion":"9.0.0"}}"#,
        ));
        assert_eq!(version_in(&undecodable_first).as_deref(), Some("9.0.0"));
        let unset = encoded("{\"id\":{\"started\":{}},\"started\":{}}\n{\"id\":{\"progress\":{}}}");
        assert_eq!(version_in(&unset), None);
    }

    fn on_windows<T>(windows: T, other: T) -> T {
        if Os::host() == Os::Windows {
            windows
        } else {
            other
        }
    }

    fn out_uri(rel: &str) -> String {
        let root = if Os::host() == Os::Windows {
            "C:/out"
        } else {
            "out"
        };
        format!("file:///{root}/{rel}")
    }

    fn localhost_uri(rel: &str) -> String {
        let root = if Os::host() == Os::Windows {
            "C:/out"
        } else {
            "out"
        };
        format!("file://localhost/{root}/{rel}")
    }

    fn want_path(root: &str, parts: &[&str]) -> PathBuf {
        let mut path = PathBuf::from(root);
        for part in parts {
            path.push(part);
        }
        path
    }

    fn out_path(rel: &str) -> PathBuf {
        let root = if Os::host() == Os::Windows {
            r"C:\out"
        } else {
            "/out"
        };
        want_path(root, &rel.split('/').collect::<Vec<_>>())
    }

    #[test]
    fn file_uri_forms() {
        assert_eq!(
            file_uri_to_path(&out_uri("a.pb")).expect("abs"),
            out_path("a.pb")
        );
        assert_eq!(
            file_uri_to_path(&localhost_uri("a.pb")).expect("localhost"),
            out_path("a.pb")
        );
        assert_eq!(
            file_uri_to_path(&out_uri("a%20b.pb")).expect("space"),
            out_path("a b.pb")
        );
        assert_eq!(
            file_uri_to_path(&localhost_uri("a%20b.pb")).expect("localhost space"),
            out_path("a b.pb")
        );
        assert_eq!(
            file_uri_to_path(&out_uri("a%2520b.pb")).expect("literal percent"),
            out_path("a%20b.pb")
        );
        assert_eq!(
            file_uri_to_path("file:///C:/").expect("drive root"),
            PathBuf::from(if Os::host() == Os::Windows {
                r"C:\"
            } else {
                "/C:/"
            })
        );
        let drive_path = on_windows(r"C:\out\a.pb", "/C:/out/a.pb");
        assert_eq!(
            file_uri_to_path("file:///C:/out/a.pb").expect("drive"),
            PathBuf::from(drive_path)
        );
        for uri in [
            "bytestream://x",
            "bytestream://remote/cache/a.pb",
            "https://example.com/a.pb",
            "/plain/path",
            "file:a.pb",
            "file:///out/a.pb?x=1",
            "file:///out/a.pb#frag",
        ] {
            assert!(
                matches!(file_uri_to_path(uri), Err(BepError::BadFileUri(_))),
                "{uri} must fail as BadFileUri"
            );
        }
        let unc_host = on_windows(Some(r"\\otherhost\out\a.pb"), None);
        let unc_share = on_windows(Some(r"\\srv\share\a#b.pb"), None);
        assert_eq!(
            file_uri_to_path("file://otherhost/out/a.pb").ok(),
            unc_host.map(PathBuf::from)
        );
        assert_eq!(
            file_uri_to_path("file://srv/share/a%23b.pb").ok(),
            unc_share.map(PathBuf::from)
        );
        let unc_relative = on_windows(Some(r"\\relative\path"), None);
        assert_eq!(
            file_uri_to_path("file://relative/path").ok(),
            unc_relative.map(PathBuf::from)
        );
    }

    #[test]
    fn verbatim_windows_workspaces_extend_normally() {
        let ws = Path::new(r"\\?\D:\a\rules_dx\rules_dx");
        let base = PathBuf::from(r"D:\a\rules_dx\rules_dx");
        let locations = OutputLocations::new(ws);
        assert_eq!(
            testlog_path(&locations, None, "//csharp/x:hello", "test.lcov", IDENTITY)
                .expect("path"),
            base.join("bazel-testlogs")
                .join("csharp/x")
                .join("hello")
                .join("coverage.dat")
        );
        assert_eq!(
            local_path_for_bep_file(ws, &["bazel-out".to_owned()], "a.pb"),
            base.join("bazel-out").join("a.pb")
        );
    }

    #[test]
    fn verbatim_share_workspaces_keep_their_share() {
        let ws = Path::new(r"\\?\UNC\h\s\ws");
        assert_eq!(
            testlog_path(
                &OutputLocations::new(ws),
                None,
                "//x:t",
                "test.lcov",
                IDENTITY
            )
            .expect("path"),
            PathBuf::from(r"\\h\s\ws")
                .join("bazel-testlogs")
                .join("x")
                .join("t")
                .join("coverage.dat")
        );
        assert_eq!(
            local_path_for_bep_file(ws, &["bazel-out".to_owned()], "a.pb"),
            PathBuf::from(r"\\h\s\ws").join("bazel-out").join("a.pb")
        );
    }

    #[test]
    fn testlogs_paths_cover_the_identity_layout() {
        let locations = OutputLocations::new(Path::new("/ws"));
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.xml", IDENTITY).expect("plain"),
            want_path("/ws", &["bazel-testlogs", "a", "t", "test.xml"])
        );
        let sharded = TestOutputIdentity {
            shard: 2,
            shard_total: 3,
            ..IDENTITY
        };
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.xml", sharded).expect("shard"),
            want_path(
                "/ws",
                &["bazel-testlogs", "a", "t", "shard_2_of_3", "test.xml"]
            )
        );
        let repeated = TestOutputIdentity {
            run: 2,
            run_total: 4,
            ..IDENTITY
        };
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.xml", repeated).expect("run"),
            want_path(
                "/ws",
                &["bazel-testlogs", "a", "t", "run_2_of_4", "test.xml"]
            )
        );
        let both = TestOutputIdentity {
            run: 2,
            run_total: 4,
            shard: 3,
            shard_total: 3,
            ..IDENTITY
        };
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.xml", both).expect("both"),
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "a",
                    "t",
                    "shard_3_of_3_run_2_of_4",
                    "test.xml"
                ]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.xml", both).expect("final attempt"),
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "a",
                    "t",
                    "shard_3_of_3_run_2_of_4",
                    "test.xml"
                ]
            )
        );
    }

    #[test]
    fn testlogs_paths_cover_retries_and_zip_outputs() {
        let locations = OutputLocations::new(Path::new("/ws"));
        let retried = TestOutputIdentity {
            attempt: 1,
            attempt_total: 2,
            ..IDENTITY
        };
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.xml", retried).expect("attempt"),
            want_path(
                "/ws",
                &["bazel-testlogs", "a", "t", "test_attempts", "attempt_1.xml"]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.lcov", retried).expect("attempt lcov"),
            want_path(
                "/ws",
                &["bazel-testlogs", "a", "t", "test_attempts", "coverage.dat"]
            )
        );
        let zip = "test.outputs__outputs.zip";
        assert_eq!(
            testlog_path(&locations, None, "//a:t", zip, IDENTITY).expect("zip"),
            want_path(
                "/ws",
                &["bazel-testlogs", "a", "t", "test.outputs", "outputs.zip"]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "//a:t", zip, retried).expect("attempt zip"),
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "a",
                    "t",
                    "test_attempts",
                    "attempt_1.outputs",
                    "outputs.zip"
                ]
            )
        );
        assert_eq!(
            testlog_path(
                &locations,
                None,
                "//a:t",
                "test.outputs_manifest__MANIFEST",
                IDENTITY
            )
            .expect("manifest"),
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "a",
                    "t",
                    "test.outputs_manifest",
                    "MANIFEST"
                ]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "//a:t", "test.stderr", IDENTITY).expect("stderr"),
            want_path("/ws", &["bazel-testlogs", "a", "t", "test.err"])
        );
        drop(testlog_path(&locations, None, "//a:t", "../x", IDENTITY).unwrap_err());
        drop(testlog_path(&locations, None, "//a:t", "test.outputs__../x", IDENTITY).unwrap_err());
    }

    #[test]
    fn testlogs_paths_cover_labels_and_roots() {
        let locations = OutputLocations::new(Path::new("/ws"));
        assert_eq!(
            testlog_path(
                &locations,
                None,
                "//core/quality:preset_parity_test",
                "test.xml",
                IDENTITY
            )
            .expect("root"),
            want_path(
                "/ws",
                &[
                    "bazel-testlogs",
                    "core/quality",
                    "preset_parity_test",
                    "test.xml"
                ]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "//cli/bep", "test.xml", IDENTITY).expect("implicit"),
            want_path("/ws", &["bazel-testlogs", "cli/bep", "bep", "test.xml"])
        );
        assert_eq!(
            testlog_path(&locations, None, "@@dep+//pkg:t", "test.xml", IDENTITY)
                .expect("external"),
            want_path(
                "/ws",
                &["bazel-testlogs", "external", "dep+", "pkg", "t", "test.xml"]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "@dep//pkg:t", "test.xml", IDENTITY).expect("apparent"),
            want_path(
                "/ws",
                &["bazel-testlogs", "external", "dep", "pkg", "t", "test.xml"]
            )
        );
        assert_eq!(
            testlog_path(&locations, None, "@@//pkg:t", "test.xml", IDENTITY)
                .expect("canonical main"),
            want_path("/ws", &["bazel-testlogs", "pkg", "t", "test.xml"])
        );
        for label in ["//pkg:", "pkg/t", "not-a-label"] {
            let err =
                testlog_path(&locations, None, label, "test.xml", IDENTITY).expect_err("must fail");
            // LCOV_EXCL_START - reason: failure arm of a test assertion, issue: 8104
            let BepError::MissingTestOutput {
                label: got,
                run,
                shard,
                attempt,
                name: _name,
                reason: _reason,
            } = err
            else {
                panic!("want MissingTestOutput, got {err:?}");
            };
            // LCOV_EXCL_STOP - reason: end failure arm of a test assertion, issue: 8104
            assert_eq!(got, label);
            assert_eq!((run, shard, attempt), (1, 1, 1));
        }
        let mut info = OutputLocations::new(Path::new("/ws"));
        info.apply_bazel_info(
            b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\n",
        );
        assert_eq!(
            testlog_path(&info, None, "//a:t", "test.xml", IDENTITY).expect("reported root"),
            want_path("/out/k8-fastbuild/testlogs", &["a", "t", "test.xml"])
        );
    }

    #[test]
    fn testlogs_paths_use_the_configuration_mnemonic() {
        let mut info = OutputLocations::new(Path::new("/ws"));
        info.apply_bazel_info(b"bazel-testlogs: /out/k8-fastbuild/testlogs\noutput_path: /out\n");
        let mnemonic = Some("k8-fastbuild-ST-2c5af747e1f8");
        assert_eq!(
            testlog_path(&info, mnemonic, "//a:t", "test.xml", IDENTITY).expect("info"),
            want_path(
                "/out",
                &[
                    "k8-fastbuild-ST-2c5af747e1f8",
                    "testlogs",
                    "a",
                    "t",
                    "test.xml"
                ]
            )
        );
        let plain = OutputLocations::new(Path::new("/ws"));
        assert_eq!(
            testlog_path(&plain, mnemonic, "//a:t", "test.xml", IDENTITY).expect("no info"),
            want_path(
                "/ws",
                &[
                    "bazel-out",
                    "k8-fastbuild-ST-2c5af747e1f8",
                    "testlogs",
                    "a",
                    "t",
                    "test.xml"
                ]
            )
        );
        for unsafe_mnemonic in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
            assert_eq!(
                testlog_path(&info, Some(unsafe_mnemonic), "//a:t", "test.xml", IDENTITY)
                    .expect("unsafe"),
                want_path("/out/k8-fastbuild/testlogs", &["a", "t", "test.xml"]),
                "{unsafe_mnemonic:?} falls back to bazel-testlogs"
            );
        }
        let layout = TestOutputIdentity {
            attempt: 1,
            attempt_total: 2,
            run: 2,
            run_total: 4,
            shard: 3,
            shard_total: 3,
        };
        assert_eq!(
            testlog_path(&info, mnemonic, "@@dep+//pkg:t", "test.xml", layout).expect("layout"),
            want_path(
                "/out",
                &[
                    "k8-fastbuild-ST-2c5af747e1f8",
                    "testlogs",
                    "external",
                    "dep+",
                    "pkg",
                    "t",
                    "shard_3_of_3_run_2_of_4",
                    "test_attempts",
                    "attempt_1.xml"
                ]
            )
        );
    }

    #[test]
    fn bazel_info_lines_fill_only_the_known_roots() {
        let mut locations = OutputLocations::new(Path::new("/ws"));
        locations.apply_bazel_info(
            b"bazel-testlogs: /out/testlogs\nexecution_root: /out/execroot\nunrelated: /x\nno_key\nexecution_root: \n",
        );
        assert_eq!(
            locations.testlogs_root(),
            PathBuf::from("/out/testlogs"),
            "bazel-testlogs wins over the workspace symlink"
        );
        assert_eq!(
            locations.prefix_testlogs_root(&["bazel-out".to_owned()]),
            Some(PathBuf::from("/out/execroot/bazel-out")),
            "execution_root parses and an empty value is ignored"
        );
        assert_eq!(locations.prefix_testlogs_root(&[]), None);
        locations.apply_bazel_info(b"");
        assert_eq!(
            locations.testlogs_root(),
            PathBuf::from("/out/testlogs"),
            "an empty info output changes nothing"
        );
        let plain = OutputLocations::new(Path::new("/ws"));
        assert_eq!(
            plain.testlogs_root(),
            want_path("/ws", &["bazel-testlogs"]),
            "without info the workspace symlink is the fallback"
        );
        assert_eq!(plain.prefix_testlogs_root(&["bazel-out".to_owned()]), None);
    }

    #[test]
    fn bytestream_fallback_paths_resolve_through_workspace_symlinks() {
        assert!(is_bytestream_uri(
            "bytestream://remote.buildbuddy.io/blobs/abc/269"
        ));
        assert!(!is_bytestream_uri(&out_uri("a.pb")));
        let ws = Path::new("/ws");
        assert_eq!(
            local_path_for_bep_file(
                ws,
                &[
                    "bazel-out".to_owned(),
                    "k8-fastbuild".to_owned(),
                    "bin".to_owned()
                ],
                "tools/docs/site/a.md"
            ),
            want_path(
                "/ws",
                &["bazel-out", "k8-fastbuild", "bin", "tools/docs/site/a.md"]
            )
        );
        let locations = OutputLocations::new(ws);
        assert_eq!(
            testlog_path(
                &locations,
                None,
                "//cli/bep:dx_bep_test",
                "test.xml",
                IDENTITY
            )
            .expect("path"),
            want_path(
                "/ws",
                &["bazel-testlogs", "cli/bep", "dx_bep_test", "test.xml"]
            )
        );
        assert_eq!(
            testlog_path(
                &locations,
                None,
                "//cli/bep:dx_bep_test",
                "test.lcov",
                IDENTITY
            )
            .expect("lcov"),
            want_path(
                "/ws",
                &["bazel-testlogs", "cli/bep", "dx_bep_test", "coverage.dat"]
            )
        );
    }

    #[test]
    fn stream_readers_report_a_read_error_instead_of_spinning() {
        let dir = dx_test_scratch::tempdir("dx-bep-");
        let error = stream_build_tool_version(dir.path()).expect_err("a directory is no stream");
        assert_ne!(error.kind(), ErrorKind::NotFound, "{error}");
    }

    #[test]
    fn progress_stderr_joins_the_stderr_of_progress_events_in_order() {
        let stream = encoded(concat!(
            "{\"id\":{\"progress\":{}},\"progress\":{\"stderr\":\"WARNING: one\\n\",\"stdout\":\"out\"}}\n",
            "{\"id\":{\"started\":{}},\"started\":{}}\n",
            "{\"id\":{\"progress\":{\"opaqueCount\":1}},\"progress\":{\"stderr\":\"INFO: two\\n\"}}",
        ));
        assert_eq!(
            progress_stderr(stream.as_slice()).expect("read"),
            "WARNING: one\nINFO: two\n"
        );
    }

    #[test]
    fn events_note_the_first_cut_or_undecodable_frame() {
        let whole = encoded(
            "{\"id\":{\"started\":{}},\"started\":{}}\n{\"id\":{\"progress\":{}},\"progress\":{}}",
        );
        let mut events = Events::new(whole.get(..whole.len() - 1).expect("cut"));
        assert_eq!(
            events.next_event().unwrap().map(|(number, _)| number),
            Some(1)
        );
        assert!(events.next_event().unwrap().is_none());
        let (number, reason) = events.tail.clone().expect("tail");
        assert_eq!(number, 2);
        assert!(reason.starts_with("cut off after "), "{reason}");

        let mut bytes = vec![0x02, 0xff, 0xfe];
        bytes.extend_from_slice(&whole);
        let mut resumed = Events::new(bytes.as_slice());
        let numbers: Vec<u64> = iter::from_fn(|| resumed.next_event().unwrap())
            .map(|(event, _)| event)
            .collect();
        assert_eq!(numbers, [2, 3]);
        let (bad_number, bad_reason) = resumed.tail.expect("tail");
        assert_eq!(bad_number, 1);
        assert!(bad_reason.starts_with("undecodable event"), "{bad_reason}");
    }

    #[test]
    fn one_read_of_the_stream_finds_what_the_separate_readers_find() {
        let whole = encoded(concat!(
            r#"{"id":{"started":{}},"started":{"uuid":"run-1"}}"#,
            "\n",
            r#"{"id":{"targetConfigured":{"label":"//a:t"}},"configured":{"targetKind":"rust_test rule"}}"#,
            "\n",
            r#"{"id":{"targetCompleted":{"label":"//a:t"}},"completed":{"success":false}}"#,
            "\n",
            r#"{"id":{"namedSet":{"id":"0"}},"namedSetOfFiles":{"files":[{"name":"a.txt","uri":"file:///w/a.txt"}]}}"#,
            "\n",
            r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsExecuted":"7"}}}"#,
        ));
        let malformed = encoded(concat!(
            r#"{"id":{},"completed":{"success":true}}"#,
            "\n",
            r#"{"id":{"targetCompleted":{"label":"//a:t"}},"completed":{"success":false}}"#,
            "\n",
            r#"{"id":{"buildMetrics":{}},"buildMetrics":{"actionSummary":{"actionsExecuted":"7"}}}"#,
        ));
        let mut undecodable = vec![0x02, 0xff, 0xfe];
        undecodable.extend_from_slice(&whole);
        let mut unreadable = whole.clone();
        unreadable.extend_from_slice(&[0xff; 11]);
        let cut = whole.get(..whole.len() - 1).expect("cut").to_vec();
        for (name, bytes, failures, actions) in [
            ("whole", whole, 1, true),
            ("empty", Vec::new(), 0, false),
            ("cut", cut, 1, false),
            ("undecodable", undecodable, 1, true),
            ("malformed", malformed, 1, true),
            ("unreadable", unreadable, 1, true),
        ] {
            let events = read_build_events(bytes.as_slice());
            assert_eq!(events.failures.failures.len(), failures, "{name}");
            assert_eq!(events.metrics.actions.is_some(), actions, "{name}");
            assert_eq!(
                events.failures,
                collect_build_failures(bytes.as_slice()),
                "{name}"
            );
            assert_eq!(
                events.metrics,
                collect_run_metrics(bytes.as_slice()),
                "{name}"
            );
            assert_eq!(
                format!("{:?}", events.outputs),
                format!("{:?}", read_output_events(bytes.as_slice())),
                "{name}"
            );
        }
    }

    #[test]
    fn complete_events_stop_before_a_partial_frame() {
        let whole = encoded(
            "{\"id\":{\"started\":{}},\"started\":{}}\n{\"id\":{\"progress\":{}},\"progress\":{}}",
        );
        let (events, used) =
            complete_events(whole.get(..whole.len() - 1).expect("cut"), 0).expect("cut frame");
        assert_eq!(events.len(), 1);
        assert!(used > 0 && used < whole.len() - 1, "{used}");
        let (all, all_used) = complete_events(&whole, 0).expect("whole");
        assert_eq!((all.len(), all_used), (2, whole.len()));
        let (rest, rest_used) = complete_events(&whole, used).expect("from the second");
        assert_eq!((rest.len(), rest_used), (1, whole.len()));
    }

    #[test]
    fn complete_events_wait_for_a_length_cut_mid_varint() {
        let event = format!(
            "{{\"id\":{{\"progress\":{{}}}},\"progress\":{{\"stdout\":\"{}\"}}}}",
            "x".repeat(200)
        );
        let whole = encoded(&event);
        assert!(whole[0] & 0x80 != 0, "the length takes two bytes");
        let (events, used) = complete_events(&whole[..1], 0).expect("half a length");
        assert_eq!((events.len(), used), (0, 0));
        let (all, all_used) = complete_events(&whole, 0).expect("whole");
        assert_eq!((all.len(), all_used), (1, whole.len()));
        let mut stream = encoded("{\"id\":{\"started\":{}},\"started\":{}}");
        stream.push(whole[0]);
        let mut read = Events::new(stream.as_slice());
        assert_eq!(
            read.next_event().expect("read").map(|(number, _)| number),
            Some(1)
        );
        assert!(read.next_event().expect("read").is_none());
        assert_eq!(
            read.tail,
            Some((2, "cut off inside the frame length".to_owned()))
        );
    }

    #[test]
    fn complete_events_reject_a_length_past_ten_bytes() {
        let mut stream = encoded("{\"id\":{\"started\":{}},\"started\":{}}");
        let bad = stream.len();
        stream.extend([0xffu8; 11]);
        assert_eq!(
            complete_events(&stream, 0),
            Err(BepError::BadFrameLength { offset: bad })
        );
        assert_eq!(
            complete_events(&stream[..bad + 9], 0).map(|(events, used)| (events.len(), used)),
            Ok((1, bad))
        );
    }

    #[test]
    fn testlog_path_rejects_a_label_package_that_leaves_the_root() {
        let locations = OutputLocations::new(Path::new("/ws"));
        for label in ["//a/../..:t", "//../x:t", "//a/./b:t", "//a:../t"] {
            assert!(
                testlog_path(&locations, None, label, "test.xml", IDENTITY).is_err(),
                "{label}"
            );
        }
    }
}
