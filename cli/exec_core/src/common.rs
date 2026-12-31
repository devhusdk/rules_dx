#[cfg(test)]
#[path = "common_tests.rs"]
mod tests;
use crate::bazel_hint;
use crate::failure::{plain_step, report_next};
use crate::guidance;
use core::cell::{Cell, RefCell};
use core::fmt;
use core::fmt::Display;
use core::fmt::Formatter;
use core::fmt::Write as _;
use core::str;
use core::time::Duration;
use dx_adopt::SourceTree;
use dx_atomic_fs::path_io::if_exists;
use dx_bep::FsArtifacts;
use dx_digest::blake3 as digest;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_output::{
    ActionCounts, ChangeEvent, ChangeKind, DiagnosticEvent, FindingRecord, NoticeEvent, OutputMode,
    Severity, Span, command_started, notice_event, write_event,
};
use dx_path::host::Os;
use dx_plan::args::Invocation;
use dx_plan::disk;
use dx_plan::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_plan::reports;
use dx_plan::reports::Destination;
use dx_plan::resolve;
use dx_plan::resolve::QueryRunner;
use dx_plan::resolve::ResolveError;
use dx_process::rc::FreeFloor;
use dx_process::{
    Runner, broken_pipe_code, operational_code, pre_exec_code, stderr_tail, stdout_io_code,
};
use dx_process_core::{NETWORK_ENV, capture, interrupted};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::Path;

use std::sync::Mutex;

pub use crate::failure::{
    Failure, emit_failure_events, error_event_of, report_failure, stopped_bazel,
};

const OFFLINE_MARKER: &str = " (offline, cache-only)";

pub const REASON_STALE_SOURCE: &str = "stale_source";

pub const REASON_UNREADABLE_SOURCE: &str = "unreadable_source";

pub const REASON_INVALID_EDITS: &str = "invalid_edits";

pub const REASON_WRITE_FAILED: &str = "write_failed";

pub const REASON_INCOMPLETE_COLLECTION: &str = "incomplete_collection";

pub const REASON_CONFLICTING_DIGESTS: &str = "conflicting_digests";

pub const REASON_CONFLICTING_CANDIDATES: &str = "conflicting_candidates";

pub const REASON_BREAKS_BUILD: &str = "breaks_build";

pub const REASON_OUTSIDE_WORKSPACE: &str = "outside_workspace";

pub const BAZEL_BUILD_FAILED: i32 = 1;
pub const BAZEL_USAGE: i32 = 2;
pub const BAZEL_TESTS_FAILED: i32 = 3;
pub const BAZEL_NO_TESTS: i32 = 4;
pub const BAZEL_INTERRUPTED: i32 = 8;
pub const BAZEL_OUT_OF_MEMORY: i32 = 33;
pub const BAZEL_INTERNAL_ERROR: i32 = 37;
const UNREADABLE_BEP_PREFIX: &str = "failed to read build events: ";
static PRESET_REWRITTEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub struct LatchedOut<'a> {
    failed: Option<(io::ErrorKind, String)>,
    inner: &'a mut dyn Write,
}
impl fmt::Debug for LatchedOut<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("LatchedOut")
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}
impl<'a> LatchedOut<'a> {
    #[inline]
    pub fn exit_code(&mut self, code: i32) -> i32 {
        self.flush().unwrap_or(());
        self.failed.as_ref().map_or(code, |failure| {
            stdout_io_code(&io::Error::new(failure.0, failure.1.clone()))
        })
    }

    fn latch<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        if let Err(error) = result.as_ref()
            && error.kind() != io::ErrorKind::Interrupted
        {
            self.failed = Some((error.kind(), error.to_string()));
        }
        result
    }

    #[inline]
    pub fn new(inner: &'a mut dyn Write) -> Self {
        LatchedOut {
            inner,
            failed: None,
        }
    }

    fn refused(&self) -> Option<io::Error> {
        self.failed.as_ref().map(|entry| {
            let (kind, message) = (&entry.0, &entry.1);
            io::Error::new(*kind, message.clone())
        })
    }
}
impl Write for LatchedOut<'_> {
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        if let Some(error) = self.refused() {
            return Err(error);
        }
        let result = self.inner.flush();
        self.latch(result)
    }

    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(error) = self.refused() {
            return Err(error);
        }
        let result = self.inner.write(buf);
        self.latch(result)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExecError {
    #[error("generated logical path {path:?} is absolute")]
    AbsoluteLogicalPath { path: String },
    #[error("env identity key {key:?} is not a single filename")]
    BadEnvKey { key: String },
    #[error("env identity key is empty")]
    EmptyEnvKey,
    #[error("generated logical path is empty")]
    EmptyLogicalPath,
    #[error("generated logical path {path:?} escapes its generation")]
    EscapingLogicalPath { path: String },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseKind {
    Cancelled,
    Clean,
    Compile,
    Findings,
    GenerateFailed,
    Host,
    Incomplete,
    NonConvergence,
    Report,
    Selection,
    Tool,
}

impl PhaseKind {
    #[inline]
    #[must_use]
    pub const fn continues(self, apply: bool) -> bool {
        match self {
            Self::Selection | Self::Host | Self::Cancelled | Self::GenerateFailed => false,
            Self::Compile => !apply,
            Self::Clean
            | Self::Findings
            | Self::NonConvergence
            | Self::Tool
            | Self::Incomplete
            | Self::Report => true,
        }
    }

    #[inline]
    #[must_use]
    pub fn from_bazel_exit(code: i32, findings: bool) -> Self {
        match code {
            0 => Self::Clean,
            _ if host_failed(code) => Self::Host,
            _ if findings => Self::Findings,
            BAZEL_BUILD_FAILED | BAZEL_TESTS_FAILED => Self::Incomplete,
            BAZEL_USAGE | BAZEL_NO_TESTS => Self::Selection,
            BAZEL_INTERRUPTED => Self::Cancelled,
            _ => Self::Tool,
        }
    }

    #[inline]
    #[must_use]
    pub const fn stop_reason(self) -> &'static str {
        match self {
            Self::Clean | Self::Findings => "finished",
            Self::NonConvergence => "did not converge",
            Self::Selection => "rejected its scope or configuration",
            Self::Tool => "failed in Bazel",
            Self::Incomplete => "returned incomplete results",
            Self::Report => "failed to write its report",
            Self::Compile => "failed to compile",
            Self::Host => "failed to run its tools",
            Self::Cancelled => "was cancelled",
            Self::GenerateFailed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhaseEffects {
    pub applied: u64,
    pub changes: u64,
    pub not_applied: u64,
}

impl PhaseEffects {
    #[inline]
    #[must_use]
    pub const fn touched(&self) -> bool {
        self.changes > 0 || self.not_applied > 0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhaseRun {
    pub code: i32,
    pub effects: PhaseEffects,
    pub kind: PhaseKind,
}
pub type Dispatch<'a> = &'a dyn Fn(&Invocation, Env<'_>) -> i32;
pub struct Env<'a> {
    pub actions: &'a ActionTally,
    pub audit_today: Option<&'a str>,
    pub ci: bool,
    pub edit_commit_json: Option<&'a str>,
    pub err: &'a mut dyn Write,
    pub nonce: u64,
    pub out: &'a mut dyn Write,
    pub pid: u32,
    pub proc_root: &'a Path,
    pub query_runner: &'a dyn QueryRunner,
    pub runner: &'a dyn Runner,
    pub temp_dir: &'a Path,
    pub tree: &'a SourceTree,
    pub workspace: &'a Path,
}
impl fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Env")
            .field("actions", &self.actions)
            .field("audit_today", &self.audit_today)
            .field("ci", &self.ci)
            .field("edit_commit_json", &self.edit_commit_json)
            .field("nonce", &self.nonce)
            .field("pid", &self.pid)
            .field("proc_root", &self.proc_root)
            .field("temp_dir", &self.temp_dir)
            .field("tree", &self.tree)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Default)]
pub struct BuildReadout {
    pub counts: Option<ActionCounts>,
    pub totals: Option<dx_bep::BuildTotals>,
}
#[derive(Debug, Default)]
pub struct ActionTally {
    bes_shown: Cell<bool>,
    bes_url: RefCell<Option<String>>,
    phase: RefCell<Option<ActionCounts>>,
    total: RefCell<Option<ActionCounts>>,
}
impl ActionTally {
    #[inline]
    pub fn bes_url(&self) -> Option<String> {
        self.bes_url.borrow().clone()
    }

    #[inline]
    pub fn record(&self, counts: &ActionCounts) {
        for cell in [&self.phase, &self.total] {
            let mut held = cell.borrow_mut();
            let sum = held.take().unwrap_or_default() + counts.clone();
            *held = Some(sum);
        }
    }

    #[inline]
    pub fn record_bes_url(&self, url: String) {
        let mut held = self.bes_url.borrow_mut();
        if held.is_none() {
            *held = Some(url);
        }
    }

    #[inline]
    pub fn take_phase(&self) -> Option<ActionCounts> {
        self.phase.borrow_mut().take()
    }

    #[inline]
    pub fn restore_phase(&self, counts: Option<ActionCounts>) {
        *self.phase.borrow_mut() = counts;
    }

    #[inline]
    pub fn take_unshown_bes_url(&self) -> Option<String> {
        let url = self
            .bes_url
            .borrow()
            .clone()
            .filter(|_| !self.bes_shown.get());
        self.bes_shown.set(self.bes_shown.get() || url.is_some());
        url
    }

    #[inline]
    pub fn total(&self) -> Option<ActionCounts> {
        self.total.borrow().clone()
    }
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub edits: Vec<(u64, u64, String)>,
    pub original_digest: [u8; 32],
    pub path: String,
}

#[derive(Debug)]
pub enum SourceRead {
    Bytes(Vec<u8>),
    Stale,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportWriteError {
    pub destination: String,
    pub reason: String,
    pub next: &'static str,
}

impl Display for ReportWriteError {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.destination, self.reason)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppExit {
    pub code: i32,
    pub signal: Option<i32>,
}

#[inline]
#[must_use]
pub fn stdout_output_code(error: &dx_output::OutputError) -> i32 {
    if error.is_broken_pipe() {
        broken_pipe_code()
    } else {
        operational_code()
    }
}

#[inline]
pub fn emit_event(out: &mut dyn Write, event: &serde_json::Value) -> Result<(), i32> {
    write_event(out, event).map_err(|error| stdout_output_code(&error))
}

#[inline]
pub fn emit_built(
    out: &mut dyn Write,
    built: Result<serde_json::Value, dx_output::OutputError>,
) -> Result<(), i32> {
    match built {
        Ok(event) => emit_event(out, &event),
        Err(error) => {
            emit_failure_events(
                out,
                &Failure::new(
                    ErrorCode::InvalidResult,
                    &format!("dx built an invalid event: {error}"),
                    operational_code(),
                ),
            )?;
            Err(operational_code())
        }
    }
}

#[inline]
pub fn kept_child(err: &mut dyn Write, child: i32, delivery: i32) -> i32 {
    if child == 0i32 {
        return delivery;
    }
    dx_output::write_stderr(
        err,
        format_args!("dx: could not write the final events to stdout; keeping exit {child}\n"),
    );
    child
}

#[inline]
#[must_use]
pub fn last_stderr_line(phase_err: &[u8]) -> String {
    String::from_utf8_lossy(phase_err)
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(|| "no stderr output".to_owned(), str::to_owned)
}

#[inline]
pub fn check_stdout_write(result: io::Result<()>) -> Result<(), i32> {
    result.map_err(|error| stdout_io_code(&error))
}

#[inline]
#[must_use]
pub fn offline_summary(summary: String, offline: bool) -> String {
    if offline {
        format!("{summary}{OFFLINE_MARKER}")
    } else {
        summary
    }
}

#[inline]
pub fn flush_out(out: &mut dyn Write) -> Result<(), i32> {
    out.flush().map_err(|error| stdout_io_code(&error))
}

#[inline]
pub fn emit_started(invocation: &Invocation, out: &mut dyn Write) -> Result<(), i32> {
    emit_built(out, command_started(invocation.command.name(), "default"))
}

#[inline]
#[must_use]
pub fn bazel_failure_code(bazel_code: i32) -> ErrorCode {
    if bazel_code == BAZEL_OUT_OF_MEMORY {
        ErrorCode::ServerOutOfMemory
    } else if bazel_code == BAZEL_INTERNAL_ERROR {
        ErrorCode::ServerCrashed
    } else {
        bazel_hint::refine(ErrorCode::BazelFailed)
    }
}

#[inline]
pub fn emit_bazel_exit(
    out: &mut dyn Write,
    code: ErrorCode,
    message: &str,
    status: i32,
) -> Result<(), i32> {
    emit_built(out, bazel_exit_event(code, message, status, "execute"))
}

#[inline]
pub fn git_output(
    runner: &dyn QueryRunner,
    workspace: &Path,
    what: &str,
    args: &[&str],
) -> Result<Vec<u8>, dx_error::DxError> {
    let mut git_argv = vec![capture::git_program().to_string_lossy().into_owned()];
    git_argv.extend(args.iter().map(ToString::to_string));
    let result = runner
        .run_query(&git_argv, workspace)
        .map_err(|error| dx_error::DxError::infra(format!("git {what} failed: {error}")))?;
    if result.code != Some(0i32) {
        let detail = resolve::git_exit_detail(&result.stderr, result.code);
        return Err(dx_error::DxError::failure(format!(
            "git {what} failed: {detail}"
        )));
    }
    Ok(result.stdout)
}

#[inline]
#[must_use]
pub const fn host_failed(code: i32) -> bool {
    matches!(
        code,
        BAZEL_OUT_OF_MEMORY | BAZEL_INTERNAL_ERROR | BAZEL_LOCAL_ENVIRONMENT_EXIT
    )
}

#[inline]
#[must_use]
pub const fn windows_env_keys(os: Os) -> &'static [&'static str] {
    match os {
        Os::Windows => &["SYSTEMROOT", "TEMP", "TMP", "USERPROFILE"],
        _ => &[],
    }
}

const NETWORK_ENV_PREFIXES: [&str; 2] = ["CARGO_HTTP_", "CARGO_NET_"];

#[inline]
#[must_use]
pub fn is_network_env(key: &str) -> bool {
    NETWORK_ENV.contains(&key)
        || NETWORK_ENV_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

#[inline]
#[must_use]
pub fn network_env() -> Vec<(String, String)> {
    network_env_of(env::vars_os())
}

#[inline]
#[must_use]
pub fn network_env_of(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    vars.filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .filter(|var| is_network_env(&var.0))
        .collect()
}

#[inline]
#[must_use]
pub fn windows_env() -> Vec<(&'static str, String)> {
    windows_env_keys(Os::host())
        .iter()
        .copied()
        .filter_map(|key| env::var(key).ok().map(|value| (key, value)))
        .collect()
}

#[inline]
pub fn read_actions(bep: &Path, tally: &ActionTally) -> Option<ActionCounts> {
    read_build_metrics(bep, tally).counts
}

#[inline]
pub fn read_build_metrics(bep: &Path, tally: &ActionTally) -> BuildReadout {
    open_events(bep).map_or_else(BuildReadout::default, |file| {
        record_metrics(dx_bep::collect_run_metrics(BufReader::new(file)), tally)
    })
}

#[inline]
pub fn read_build_events(
    bep: &Path,
    tally: &ActionTally,
) -> (
    BuildReadout,
    Option<(dx_bep::OutputEvents, dx_bep::BuildFailures)>,
) {
    let Some(file) = open_events(bep) else {
        return (BuildReadout::default(), None);
    };
    let dx_bep::BuildEvents {
        failures,
        metrics,
        outputs,
    } = dx_bep::read_build_events(BufReader::new(file));
    (record_metrics(metrics, tally), Some((outputs, failures)))
}

fn open_events(bep: &Path) -> Option<File> {
    if_exists(File::open(bep)).unwrap_or_else(|error| {
        tracing::info!(%error, path = %bep.display(), "cannot read the build events");
        None
    })
}

fn record_metrics(metrics: dx_bep::RunMetrics, tally: &ActionTally) -> BuildReadout {
    if let Some(url) = metrics.bes_url {
        tally.record_bes_url(url);
    }
    let counts = metrics.actions.map(|summary| ActionCounts {
        created: summary.created,
        executed: summary.executed,
        disk: summary.disk_cache_hits,
        remote: summary.remote_cache_hits,
        local: summary.local_cache_hits,
        process_kinds: summary.process_kinds,
        process_total: summary.process_total,
    });
    if let Some(found) = &counts {
        tally.record(found);
    }
    BuildReadout {
        counts,
        totals: metrics.totals,
    }
}

#[inline]
pub fn print_actions(output: OutputMode, tally: &ActionTally, err: &mut dyn Write) {
    if !dx_output::dx_text_visible(&output) {
        return;
    }
    let Some(counts) = tally.total() else {
        return;
    };
    if let Some(line) = counts.processes_line() {
        dx_output::write_stderr(err, format_args!("dx: {line}\n"));
    }
    dx_output::write_stderr(err, format_args!("{}\n", actions_line(&counts)));
}

#[must_use]
#[inline]
pub fn wall_time(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let minutes_total = seconds.div_euclid(60);
    match (
        minutes_total.div_euclid(60),
        minutes_total.rem_euclid(60),
        seconds.rem_euclid(60),
    ) {
        (0, 0, _) => format!("{:.1}s", elapsed.as_secs_f64()),
        (0, minutes, rest) => format!("{minutes}m{rest:02}s"),
        (hours, minutes, rest) => format!("{hours}h{minutes:02}m{rest:02}s"),
    }
}

#[must_use]
#[inline]
pub fn phase_line(label: &str, elapsed: Duration, counts: Option<&ActionCounts>) -> String {
    let processes = counts
        .and_then(ActionCounts::processes_line)
        .map(|line| format!(", {}", line.trim_end_matches('.')))
        .unwrap_or_default();
    format!("dx: phase {label}: {}{processes}", wall_time(elapsed))
}

#[inline]
pub fn print_phase(
    output: OutputMode,
    tally: &ActionTally,
    (label, elapsed): (&str, Duration),
    counts: Option<ActionCounts>,
    err: &mut dyn Write,
) -> Option<ActionCounts> {
    let unshown = tally.take_unshown_bes_url();
    if !dx_output::dx_text_visible(&output) {
        return counts;
    }
    if let Some(url) = unshown {
        dx_output::write_stderr(err, format_args!("dx: BES results: {url}\n"));
    }
    dx_output::write_stderr(
        err,
        format_args!("{}\n", phase_line(label, elapsed, counts.as_ref())),
    );
    counts
}

fn actions_line(counts: &ActionCounts) -> String {
    let cached = counts.cached();
    format!(
        "dx: {} actions, {} executed, {cached} cached ({} local, {} disk, {} remote)",
        counts.executed.saturating_add(cached),
        counts.executed,
        counts.local,
        counts.disk,
        counts.remote
    )
}

#[inline]
#[must_use]
pub fn bep_error_code(error: &dx_error::DxError) -> ErrorCode {
    if error.message().starts_with(UNREADABLE_BEP_PREFIX) {
        ErrorCode::UnreadableBep
    } else {
        ErrorCode::InvalidBep
    }
}

#[inline]
pub fn collect_targets(
    bep: &Path,
    group: &str,
    workspace: &Path,
) -> Result<Vec<dx_bep::TargetOutput>, dx_error::DxError> {
    let events = read_output_events(bep)?;
    Ok(own_account(&events, group, workspace, &dx_bep::Foreign::default())?.targets)
}

#[inline]
pub fn collect_output_account(
    bep: &Path,
    group: &str,
    workspace: &Path,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    let events = read_output_events(bep)?;
    partial_account(&events, group, workspace, &dx_bep::Foreign::default())
}

#[inline]
pub fn read_output_events(bep: &Path) -> Result<dx_bep::OutputEvents, dx_error::DxError> {
    let file = File::open(bep)
        .map_err(|err| dx_error::DxError::failure(format!("{UNREADABLE_BEP_PREFIX}{err}")))?;
    Ok(dx_bep::read_output_events(BufReader::new(file)))
}

#[inline]
pub fn own_account(
    events: &dx_bep::OutputEvents,
    group: &str,
    workspace: &Path,
    foreign: &dx_bep::Foreign,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    let account = partial_account(events, group, workspace, foreign)?;
    let truncation = match &account.problem {
        Some(problem) => problem.clone(),
        None if !account.ended => "ended before Bazel's last event".to_owned(),
        None => return Ok(account),
    };
    Err(dx_error::DxError::failure(format!(
        "invalid build events: {truncation}"
    )))
}

#[inline]
pub fn partial_account(
    events: &dx_bep::OutputEvents,
    group: &str,
    workspace: &Path,
    foreign: &dx_bep::Foreign,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    let config = dx_bep::CollectorConfig::new(group)
        .map_err(|err| dx_error::DxError::failure(format!("invalid BEP config: {err}")))?
        .without(foreign.clone());
    events
        .account(&config, &FsArtifacts, Some(workspace))
        .map_err(|err| dx_error::DxError::failure(format!("invalid build events: {err}")))
}

#[inline]
#[must_use]
pub fn read_verified(file: &Path, expected: &[u8; 32]) -> SourceRead {
    match fs::read(file) {
        Err(_) => SourceRead::Unreadable,
        Ok(bytes) => {
            if digest(&bytes) == *expected {
                SourceRead::Bytes(bytes)
            } else {
                SourceRead::Stale
            }
        }
    }
}

#[inline]
pub fn set_field(value: &mut serde_json::Value, key: &str, field: impl Into<serde_json::Value>) {
    if let Some(map) = value.as_object_mut() {
        let _unused1 = map.insert(key.to_owned(), field.into());
    }
}

#[inline]
#[must_use]
pub fn apply_to_bytes(original: &[u8], edits: &[(u64, u64, String)]) -> Option<Vec<u8>> {
    let text = str::from_utf8(original).ok()?;
    let mut candidate = Vec::with_capacity(original.len());
    let mut cursor = 0usize;
    for entry in edits {
        let (start, end, replacement) = (&entry.0, &entry.1, &entry.2);
        let (start, end) = (
            usize::try_from(*start).unwrap_or(usize::MAX),
            usize::try_from(*end).unwrap_or(usize::MAX),
        );
        if start < cursor || start > end {
            return None;
        }
        let _unused2 = text.get(start..end)?;
        candidate.extend_from_slice(text.get(cursor..start)?.as_bytes());
        candidate.extend_from_slice(replacement.as_bytes());
        cursor = end;
    }
    candidate.extend_from_slice(text.get(cursor..)?.as_bytes());
    Some(candidate)
}

fn place(path: Option<&String>, span: Option<Span>) -> String {
    match (path, span) {
        (Some(path), Some((start, _))) => format!("{path}:{}:{}", start.line, start.column),
        (Some(path), None) => path.clone(),
        (None, _) => "(no file)".to_owned(),
    }
}

fn severity_word(severity: Severity, color: bool) -> String {
    let name = severity.name();
    let code = match severity {
        Severity::Error => "31",
        Severity::Warning => "33",
        Severity::Info => return name.to_owned(),
    };
    if color {
        format!("\x1b[{code}m{name}\x1b[0m")
    } else {
        name.to_owned()
    }
}

#[inline]
#[must_use]
pub fn findings_summary(diagnostics: &[DiagnosticEvent], targets: usize) -> String {
    let count = |severity: Severity| {
        diagnostics
            .iter()
            .filter(|item| item.severity == severity)
            .count()
    };
    let (errors, warnings, infos) = (
        count(Severity::Error),
        count(Severity::Warning),
        count(Severity::Info),
    );
    if diagnostics.is_empty() && targets == 0 {
        return "nothing checked: no selected target has this check".to_owned();
    }
    if diagnostics.is_empty() {
        return format!("no findings in {targets} target(s)");
    }
    let files: BTreeSet<_> = diagnostics
        .iter()
        .filter_map(|item| item.path.as_deref())
        .collect();
    let fixable = diagnostics.iter().filter(|item| item.fixable).count();
    let mut line = format!("{errors} error(s), {warnings} warning(s)");
    if infos > 0 {
        write!(line, ", {infos} info").unwrap_or_default();
    }
    write!(line, " in {} file(s)", files.len()).unwrap_or_default();
    if fixable > 0 {
        write!(line, ", {fixable} fixable with --apply").unwrap_or_default();
    }
    line
}

#[inline]
#[must_use]
pub fn text_finding(record: &FindingRecord) -> String {
    text_finding_colored(record, dx_output::color_enabled())
}

fn text_finding_colored(record: &FindingRecord, color: bool) -> String {
    let diagnostic = &record.diagnostic;
    let span = diagnostic.range.and(record.span);
    let mut line = format!(
        "{}: {}: {} [{}",
        place(diagnostic.path.as_ref(), span),
        severity_word(diagnostic.severity, color),
        diagnostic.message,
        diagnostic.tool
    );
    if let Some(rule) = diagnostic.rule.as_ref() {
        if rule.starts_with(&format!("{}/", diagnostic.tool)) {
            line.truncate(line.len() - diagnostic.tool.len());
        } else {
            line.push('/');
        }
        line.push_str(rule);
    }
    line.push(']');
    if diagnostic.fixable {
        line.push_str(" (fixable)");
    } else if let Some(reason) = diagnostic.unfixable_reason.as_ref() {
        write!(line, " (not fixable: {reason})").unwrap_or_default();
    }
    if record.count > 1 {
        write!(line, " (x{})", record.count).unwrap_or_default();
    }
    for (index, item) in diagnostic.related.iter().enumerate() {
        line.push_str("\n  ");
        line.push_str(&item.role);
        line.push_str(": ");
        line.push_str(&item.message);
        if let Some(path) = item.path.as_ref() {
            let related_span = item
                .range
                .and_then(|_| record.related_spans.get(index).copied().flatten());
            line.push_str(" (");
            line.push_str(&place(Some(path), related_span));
            line.push(')');
        }
        if let Some(replacement) = item.replacement.as_ref() {
            line.push_str(" suggests `");
            line.push_str(replacement);
            line.push('`');
            if let Some(applicability) = item.applicability.as_ref() {
                line.push_str(" [");
                line.push_str(applicability);
                line.push(']');
            }
        }
    }
    line
}

#[inline]
pub fn pre_exec(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    message: &str,
) -> i32 {
    report_failure(output, out, err, &Failure::invalid_arguments(message))
}

#[inline]
pub fn refusal_dx_error(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &dx_error::DxError,
) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(
            ErrorCode::InvalidArguments,
            error.message(),
            error.exit_code(),
        )
        .with_location(error.location().cloned())
        .without_usage(),
    )
}

#[inline]
pub fn refusal(output: OutputMode, out: &mut dyn Write, err: &mut dyn Write, message: &str) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(ErrorCode::InvalidArguments, message, pre_exec_code()).without_usage(),
    )
}

#[inline]
pub fn resolve_failed(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &ResolveError,
) -> i32 {
    report_failure(output, out, err, &Failure::resolve(error))
}

#[inline]
pub fn dependency_sets_failed(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &dx_adopt::dependency_sets::DependencySetsError,
) -> i32 {
    report_failure(output, out, err, &Failure::dependency_sets(error))
}

#[inline]
pub fn bazel_exit_event(
    code: ErrorCode,
    message: &str,
    status: i32,
    phase: &'static str,
) -> Result<serde_json::Value, dx_output::OutputError> {
    let hint = bazel_hint::recorded_as(code);
    let next = hint
        .as_ref()
        .map_or_else(|| code.next(), |hint| hint.next.as_str());
    let message = bazel_hint::name_toolchain(message, hint.as_ref());
    let location = match (code, &hint) {
        (
            ErrorCode::ApplicationFailed
            | ErrorCode::ServerCrashed
            | ErrorCode::ServerOutOfMemory
            | ErrorCode::TestsFailed,
            _,
        ) => None,
        (_, Some(hint)) => hint.location.clone(),
        (_, None) => stderr_tail::last_bazel_error(),
    };
    dx_output::failure_event(
        code,
        &message,
        Some(phase),
        &dx_output::FailureFacts {
            cause: code.cause().name(),
            status: Some(status),
            excerpt: None,
            location: location.as_ref(),
            next: Some(plain_step(next)),
        },
    )
}

#[inline]
pub fn report_write_failed(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    name: &str,
    error: &ReportWriteError,
) -> Result<(), i32> {
    report_failed(
        out,
        err,
        output,
        &format!("failed to write {name} report to {error}"),
        error.next,
    )
}

#[inline]
pub fn report_failed(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    detail: &str,
    next: &str,
) -> Result<(), i32> {
    dx_output::write_stderr(
        err,
        format_args!("dx: {}: {detail}\n{next}\n", ErrorCode::ReportFailed.name()),
    );
    if output != OutputMode::Json {
        return Ok(());
    }
    let facts = dx_output::FailureFacts {
        cause: ErrorCode::ReportFailed.cause().name(),
        status: None,
        excerpt: None,
        location: None,
        next: Some(plain_step(next)),
    };
    emit_built(
        out,
        dx_output::failure_event(ErrorCode::ReportFailed, detail, None, &facts),
    )
}

#[inline]
pub fn write_report_file(
    workspace: &Path,
    destination: &str,
    document: &str,
) -> Result<(), ReportWriteError> {
    let target = reports::resolve_destination(workspace, destination);
    let display = target.display().to_string();
    if target.is_dir() {
        return Err(ReportWriteError {
            destination: display,
            reason: "destination is a directory".to_owned(),
            next: guidance::REPORT_IS_DIRECTORY_NEXT,
        });
    }
    let parent_missing = target
        .parent()
        .is_none_or(|parent| parent.as_os_str().is_empty() || !parent.is_dir());
    if parent_missing {
        let parent = target
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default();
        return Err(ReportWriteError {
            destination: display,
            reason: format!("parent directory {parent} does not exist"),
            next: guidance::REPORT_PARENT_MISSING_NEXT,
        });
    }
    dx_atomic_fs::write_scratch(&target, document.as_bytes()).map_err(|error| ReportWriteError {
        destination: display,
        reason: error.to_string(),
        next: guidance::report_write_next(error.kind()),
    })
}

#[inline]
pub fn write_report_document(
    out: &mut dyn Write,
    workspace: &Path,
    destination: &Destination,
    document: &str,
) -> Result<(), ReportWriteError> {
    match destination {
        Destination::Stdout => out
            .write_all(document.as_bytes())
            .and_then(|()| out.write_all(b"\n"))
            .map_err(|error| ReportWriteError {
                destination: "-".to_owned(),
                reason: error.to_string(),
                next: guidance::REPORT_STDOUT_NEXT,
            }),
        Destination::File(path) => write_report_file(workspace, path, document),
    }
}

#[inline]
pub fn operational_output(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    code: ErrorCode,
    message: &str,
) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(code, message, operational_code()),
    )
}

#[inline]
pub fn operational(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    code: ErrorCode,
    message: &str,
) -> i32 {
    operational_output(invocation.output, out, err, code, message)
}

#[inline]
pub fn report_dx_error(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    code: ErrorCode,
    error: &dx_error::DxError,
) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(code, error.message(), error.exit_code())
            .with_location(error.location().cloned()),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BazelEnd {
    Exited(i32),
    Signalled,
}

#[inline]
pub fn run_bazel_to_end(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    env: &[(&str, &str)],
) -> Result<BazelEnd, i32> {
    warn_low_disk(output, out, err, runner, workspace, argv)?;
    let status = runner.run(argv, workspace, env);
    if status.as_ref().is_ok_and(|ended| ended.code.is_none()) {
        return match host_failure(output, out, err, runner, workspace, argv, None) {
            Some(exit) => Err(exit),
            None => Ok(BazelEnd::Signalled),
        };
    }
    bazel_exit(output, out, err, runner, workspace, argv, status).map(BazelEnd::Exited)
}

#[inline]
pub fn run_bazel_output(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    env: &[(&str, &str)],
) -> Result<i32, i32> {
    match run_bazel_to_end(output, out, err, workspace, runner, argv, env)? {
        BazelEnd::Exited(code) => Ok(code),
        BazelEnd::Signalled => Err(report_failure(output, out, err, &stopped_bazel())),
    }
}

#[inline]
pub fn run_bazel_watched(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    watch: &mut dyn FnMut(&mut dyn Write, &mut dyn Write),
) -> Result<i32, i32> {
    warn_low_disk(invocation.output, out, err, runner, workspace, argv)?;
    let status = {
        let streams = RefCell::new((&mut *out, &mut *err, watch));
        runner.run_watched(argv, workspace, &[], &|| {
            let mut streams = streams.borrow_mut();
            let parts = &mut *streams;
            let (run_out, run_err, run_watch) = (&mut parts.0, &mut parts.1, &mut parts.2);
            run_watch(&mut **run_out, &mut **run_err);
        })
    };
    bazel_exit(invocation.output, out, err, runner, workspace, argv, status)
}

#[inline]
pub fn run_bazel_withdrawable(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    withdraw: &dyn Fn() -> bool,
) -> Result<Option<i32>, i32> {
    warn_low_disk(invocation.output, out, err, runner, workspace, argv)?;
    match runner
        .run_withdrawable(argv, workspace, &[], withdraw)
        .transpose()
    {
        None => Ok(None),
        Some(status) => {
            bazel_exit(invocation.output, out, err, runner, workspace, argv, status).map(Some)
        }
    }
}

#[inline]
pub fn warn_scope_excluded(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    kept: &[String],
) -> Result<(), i32> {
    for label in kept {
        let message =
            format!("{label} is excluded by `# dx:exclude`; running it because it was named");
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {message}\n", NoticeCode::ScopeExcluded.name()),
        );
        if output == OutputMode::Json {
            emit_built(
                out,
                notice_event(&NoticeEvent::warning(NoticeCode::ScopeExcluded, message)),
            )?;
        }
    }
    Ok(())
}

fn warn_low_disk(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    runner: &dyn Runner,
    workspace: &Path,
    argv: &[String],
) -> Result<(), i32> {
    let floor = dx_process::rc::current().free_floor(argv);
    warn_low_disk_below(output, out, err, runner, workspace, argv, floor.as_ref())
}

fn warn_low_disk_below(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    runner: &dyn Runner,
    workspace: &Path,
    argv: &[String],
    floor: Option<&FreeFloor>,
) -> Result<(), i32> {
    if dx_process::is_ci() {
        return Ok(());
    }
    let below = disk::warn_below(env::var(dx_env_vars::DISK_WARN_BELOW_BYTES).ok().as_deref());
    let probe = |item: &Path| runner.free_disk_bytes(item);
    let breached = floor.filter(|_| below > 0).and_then(|floor| {
        floor
            .dirs
            .iter()
            .filter_map(|dir| probe(dir).map(|free| (dir, free)))
            .filter(|&(_, free)| free < floor.bytes)
            .min_by_key(|&(_, free)| free)
            .map(|(dir, free)| disk::floor_message(dir, free, &floor.option))
    });
    let Some(message) = breached.or_else(|| {
        disk::low(&probe, workspace, argv, below).map(|(path, free)| disk::low_message(&path, free))
    }) else {
        return Ok(());
    };
    if !runner.claim_low_disk_warning() {
        return Ok(());
    }
    dx_output::write_stderr(
        err,
        format_args!("dx: {}: {message}\n", NoticeCode::DiskLow.name()),
    );
    if output != OutputMode::Json {
        return Ok(());
    }
    emit_built(
        out,
        notice_event(&NoticeEvent::warning(NoticeCode::DiskLow, message)),
    )?;
    flush_out(out)
}

fn host_failure(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    runner: &dyn Runner,
    workspace: &Path,
    argv: &[String],
    code: Option<i32>,
) -> Option<i32> {
    let host_ended = code.map_or_else(
        || interrupted().is_none(),
        |code| matches!(code, BAZEL_LOCAL_ENVIRONMENT_EXIT | BAZEL_INTERNAL_ERROR),
    );
    if !host_ended {
        return None;
    }
    let (path, free) = disk::shortage(&|item| runner.free_disk_bytes(item), workspace, argv)?;
    let mut failure = Failure::new(
        ErrorCode::DiskFull,
        &disk::full_message(code, &path, free),
        code.unwrap_or_else(operational_code),
    )
    .without_usage();
    failure.status = code;
    failure.phase = Some("execute");
    Some(report_failure(output, out, err, &failure))
}

fn child_exit(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    status: io::Result<dx_process::ChildStatus>,
) -> Result<i32, i32> {
    let status = match status {
        Ok(status) => status,
        Err(error) => {
            return Err(operational_output(
                output,
                out,
                err,
                ErrorCode::LaunchFailed,
                &format!("failed to launch Bazel: {error}"),
            ));
        }
    };
    match status.code {
        Some(code) => Ok(code),
        None => Err(report_failure(output, out, err, &stopped_bazel())),
    }
}

fn bazel_exit(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    runner: &dyn Runner,
    workspace: &Path,
    argv: &[String],
    status: io::Result<dx_process::ChildStatus>,
) -> Result<i32, i32> {
    if let Ok(ended) = &status
        && let Some(exit) = host_failure(output, out, err, runner, workspace, argv, ended.code)
    {
        return Err(exit);
    }
    child_exit(output, out, err, status)
}

#[inline]
pub fn run_bazel(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    env: &[(&str, &str)],
) -> Result<i32, i32> {
    run_bazel_output(invocation.output, out, err, workspace, runner, argv, env)
}

fn app_exit(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    status: io::Result<dx_process::ChildStatus>,
) -> Result<AppExit, i32> {
    if let Ok(exit) = status.as_ref()
        && exit.code.is_none()
        && let Some(signo) = exit.signal
    {
        return Ok(AppExit {
            code: dx_process::interrupted_code(signo),
            signal: Some(signo),
        });
    }
    child_exit(output, out, err, status).map(|code| AppExit { code, signal: None })
}

#[inline]
pub fn app_signalled_line(err: &mut dyn Write, label: &str, signo: i32) {
    dx_output::write_stderr(
        err,
        format_args!(
            "dx: {}: bazel run {label} terminated by signal {signo}\n",
            ErrorCode::ApplicationFailed.name()
        ),
    );
    report_next(err, ErrorCode::ApplicationFailed);
}

#[inline]
pub fn app_exited_line(err: &mut dyn Write, label: &str, code: i32) {
    dx_output::write_stderr(err, format_args!("dx: {label} exited {code}\n"));
}

#[inline]
pub fn run_bazel_app(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    env: &[(&str, &str)],
) -> Result<AppExit, i32> {
    let status = runner
        .run_app(argv, workspace, env, None, &[])
        .map(|status| status.unwrap_or_else(|| dx_process::ChildStatus::signalled(None)));
    app_exit(invocation.output, out, err, status)
}

#[inline]
pub fn run_bazel_app_withdrawable(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    runner: &dyn Runner,
    argv: &[String],
    withdraw: &dyn Fn() -> bool,
) -> Result<Option<AppExit>, i32> {
    match runner
        .run_app(argv, workspace, &[], Some(withdraw), &[])
        .transpose()
    {
        None => Ok(None),
        Some(status) => app_exit(invocation.output, out, err, status).map(Some),
    }
}

#[inline]
#[must_use]
pub fn change_event_for(change: &FileChange) -> ChangeEvent {
    let mut edits = Vec::with_capacity(change.edits.len());
    for entry in &change.edits {
        let (start, end, replacement) = (&entry.0, &entry.1, &entry.2);
        edits.push(dx_output::Edit {
            start: *start,
            end: *end,
            replacement: replacement.clone(),
        });
    }
    ChangeEvent {
        path: change.path.clone(),
        kind: ChangeKind::Modify,
        source_digest: Some(dx_digest::to_hex(&change.original_digest)),
        edits,
    }
}

#[inline]
pub fn remove_scratch(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tracing::info!(%error, path = %path.display(), "cannot remove scratch file"),
    }
}

const fn temp_var(os: Os) -> &'static str {
    match os {
        Os::Windows => "TMP or TEMP",
        _ => "TMPDIR",
    }
}

#[must_use]
#[inline]
pub fn temp_path_not_utf8(os: Os) -> String {
    format!(
        "temporary event path is not UTF-8; set {} to a directory with a UTF-8 path",
        temp_var(os)
    )
}

#[inline]
pub fn record_preset_rewritten(paths: impl IntoIterator<Item = String>) {
    if let Ok(mut list) = PRESET_REWRITTEN.lock() {
        list.extend(paths);
    }
}

#[inline]
pub fn preset_rewritten() -> Vec<String> {
    PRESET_REWRITTEN
        .lock()
        .map(|list| list.clone())
        .unwrap_or_default()
}
