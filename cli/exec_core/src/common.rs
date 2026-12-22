#[cfg(test)]
#[path = "common_tests.rs"]
mod tests;
use crate::bazel_hint;
use crate::failure::{code_step, plain_step, report_next};
use crate::guidance;
use core::cell::{Cell, RefCell};
use core::fmt;
use core::fmt::Display;
use core::fmt::Formatter;
use core::fmt::Write as _;
use core::str;
use core::time::Duration;
use dx_adopt::SourceTree;
use dx_bep::ArtifactReader;
use dx_digest::blake3 as digest;
use dx_error::code::{Cause, ErrorCode};
use dx_output::{
    ActionCounts, ChangeEvent, ChangeKind, DiagnosticEvent, FindingRecord, NoticeEvent, OutputMode,
    Severity, Span, command_started, notice_event, write_event,
};
use dx_path::host::Os;
use dx_plan::args::Invocation;
use dx_plan::disk;
use dx_plan::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_plan::disk::WARN_BELOW_ENV;
use dx_plan::reports;
use dx_plan::reports::Destination;
use dx_plan::resolve;
use dx_plan::resolve::QueryRunner;
use dx_plan::resolve::ResolveError;
use dx_process::{Runner, broken_pipe_code, operational_code, pre_exec_code, stdout_io_code};
use dx_process_core::capture;
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::Path;

use std::sync::Mutex;

pub use crate::failure::{
    CODE_ANALYSIS_FAILED, CODE_APPLICATION_FAILED, CODE_BAZEL_FAILED, CODE_DISK_FULL,
    CODE_INVALID_ARGUMENTS, CODE_INVALID_CONFIG, CODE_SERVER_CRASHED, CODE_SERVER_OUT_OF_MEMORY,
    CODE_TESTS_FAILED, Failure, emit_failure_events, report_failure,
};

pub use crate::notice_codes::*;

const OFFLINE_MARKER: &str = " (offline, cache-only)";

const FROZEN_MARKER: &str = " (frozen, no resolution changes)";

pub const REASON_STALE_SOURCE: &str = "stale_source";

pub const REASON_UNREADABLE_SOURCE: &str = "unreadable_source";

pub const REASON_INVALID_EDITS: &str = "invalid_edits";

pub const REASON_WRITE_FAILED: &str = "write_failed";

pub const REASON_INCOMPLETE_COLLECTION: &str = "incomplete_collection";

pub const REASON_CONFLICTING_DIGESTS: &str = "conflicting_digests";

pub const REASON_CONFLICTING_CANDIDATES: &str = "conflicting_candidates";

pub const REASON_OUTSIDE_WORKSPACE: &str = "outside_workspace";

pub const CODE_LAUNCH_FAILED: &str = ErrorCode::LaunchFailed.name();

pub const CODE_BAZEL_SIGNALLED: &str = ErrorCode::BazelSignalled.name();

pub const CODE_DISK_LOW: &str = "disk_low";

pub const CODE_SCOPE_EXCLUDED: &str = "scope_excluded";
pub const CODE_UNREADABLE_BEP: &str = ErrorCode::UnreadableBep.name();
pub const CODE_INVALID_BEP: &str = ErrorCode::InvalidBep.name();
pub const CODE_DIFF_FAILED: &str = ErrorCode::DiffFailed.name();
pub const CODE_REPORT_FAILED: &str = ErrorCode::ReportFailed.name();
pub const CODE_COLLECTION_FAILED: &str = ErrorCode::CollectionFailed.name();
pub const CODE_VERIFICATION_FAILED: &str = ErrorCode::VerificationFailed.name();
pub const CODE_NOT_CONVERGED: &str = ErrorCode::NotConverged.name();
pub const CODE_COVERAGE_BELOW_MINIMUM: &str = ErrorCode::CoverageBelowMinimum.name();

pub const CODE_NO_COVERAGE_COLLECTOR: &str = ErrorCode::NoCoverageCollector.name();

pub const CODE_COVERAGE_EMPTY: &str = "coverage_empty";

pub const CODE_COVERAGE_SOURCES_INCOMPLETE: &str = ErrorCode::CoverageSourcesIncomplete.name();
pub const CODE_COVERAGE_SOURCES: &str = "coverage_sources";
pub const CODE_CHANGED_LINE_BELOW_MINIMUM: &str = ErrorCode::ChangedLineBelowMinimum.name();
pub const CODE_CHANGED_LINE_INCOMPLETE: &str = ErrorCode::ChangedLineIncomplete.name();
pub const CODE_CHANGED_LINE_UNAVAILABLE: &str = ErrorCode::ChangedLineUnavailable.name();
pub const CODE_COMMITS_UNAVAILABLE: &str = ErrorCode::CommitsUnavailable.name();
pub const CODE_CLEAN_FAILED: &str = ErrorCode::CleanFailed.name();
pub const CODE_CLEAN_REMOVED: &str = "clean_removed";
pub const CODE_LOCK_CURRENT: &str = "lock_current";
pub const CODE_LOCK_UPDATED: &str = "lock_updated";
pub const CODE_LOCK_STALE: &str = ErrorCode::LockStale.name();
pub const CODE_LOCK_MISSING: &str = ErrorCode::LockMissing.name();
pub const CODE_LOCK_FAILED: &str = ErrorCode::LockFailed.name();
pub const CODE_INVALID_RESULT: &str = ErrorCode::InvalidResult.name();
pub const CODE_GENERATION_FAILED: &str = ErrorCode::GenerationFailed.name();
pub const CODE_MANAGED_COMMIT_FAILED: &str = ErrorCode::ManagedCommitFailed.name();
pub const CODE_MANAGED_NO_CAPABILITY: &str = ErrorCode::NoCapability.name();
pub const CODE_AUDIT_FAILED: &str = ErrorCode::AuditFailed.name();
pub const CODE_UPDATE_FAILED: &str = ErrorCode::UpdateFailed.name();
pub const CODE_UPDATE_WIDEN_FAILED: &str = ErrorCode::UpdateWidenFailed.name();
pub const CODE_OFFLINE_REQUIRED: &str = ErrorCode::OfflineRequired.name();
pub const CODE_FROZEN_LOCKED: &str = ErrorCode::FrozenLocked.name();
pub const CODE_BACKEND_UNAVAILABLE: &str = ErrorCode::BackendUnavailable.name();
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
            _ if server_died(code) => Self::Host,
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
#[derive(Debug, Clone, Copy)]
pub struct FsArtifacts;

impl ArtifactReader for FsArtifacts {
    #[inline]
    fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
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
                    CODE_INVALID_RESULT,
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
#[must_use]
pub fn frozen_summary(summary: String, frozen: bool) -> String {
    if frozen {
        format!("{summary}{FROZEN_MARKER}")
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
pub fn bazel_failure_code(bazel_code: i32) -> &'static str {
    if bazel_code == BAZEL_OUT_OF_MEMORY {
        CODE_SERVER_OUT_OF_MEMORY
    } else if bazel_code == BAZEL_INTERNAL_ERROR {
        CODE_SERVER_CRASHED
    } else {
        bazel_hint::refine(CODE_BAZEL_FAILED)
    }
}

#[inline]
pub fn emit_bazel_exit(
    out: &mut dyn Write,
    code: &str,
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
pub const fn server_died(code: i32) -> bool {
    code == BAZEL_OUT_OF_MEMORY || code == BAZEL_INTERNAL_ERROR
}

#[inline]
#[must_use]
pub const fn windows_env_keys(os: Os) -> &'static [&'static str] {
    match os {
        Os::Windows => &["SYSTEMROOT", "TEMP", "TMP", "USERPROFILE"],
        _ => &[],
    }
}

const NETWORK_ENV_NAMES: [&str; 8] = [
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

const NETWORK_ENV_PREFIXES: [&str; 2] = ["CARGO_HTTP_", "CARGO_NET_"];

#[inline]
#[must_use]
pub fn is_network_env(key: &str) -> bool {
    NETWORK_ENV_NAMES.contains(&key)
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
    let Ok(file) = File::open(bep) else {
        return BuildReadout::default();
    };
    let metrics = dx_bep::collect_run_metrics(BufReader::new(file));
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
pub fn bep_error_code(error: &dx_error::DxError) -> &'static str {
    if error.message().starts_with(UNREADABLE_BEP_PREFIX) {
        CODE_UNREADABLE_BEP
    } else {
        CODE_INVALID_BEP
    }
}

#[inline]
pub fn collect_targets(
    bep: &Path,
    group: &str,
    workspace: &Path,
) -> Result<Vec<dx_bep::TargetOutput>, dx_error::DxError> {
    let account = collect_output_account(bep, group, workspace)?;
    if let Some(problem) = account.problem {
        return Err(dx_error::DxError::failure(format!(
            "invalid build events: {problem}"
        )));
    }
    Ok(account.targets)
}

#[inline]
pub fn collect_output_account(
    bep: &Path,
    group: &str,
    workspace: &Path,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    collect_own_account(bep, group, workspace, &dx_bep::Foreign::default())
}

#[inline]
pub fn collect_own_account(
    bep: &Path,
    group: &str,
    workspace: &Path,
    foreign: &dx_bep::Foreign,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    own_account(&read_output_events(bep)?, group, workspace, foreign)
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
        &Failure::new(CODE_INVALID_ARGUMENTS, error.message(), error.exit_code()).without_usage(),
    )
}

#[inline]
pub fn refusal(output: OutputMode, out: &mut dyn Write, err: &mut dyn Write, message: &str) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(CODE_INVALID_ARGUMENTS, message, pre_exec_code()).without_usage(),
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
    code: &str,
    message: &str,
    status: i32,
    phase: &'static str,
) -> Result<serde_json::Value, dx_output::OutputError> {
    let next = code_step(code);
    dx_output::failure_event(
        code,
        message,
        Some(phase),
        &dx_output::FailureFacts {
            cause: Cause::of(code).name(),
            status: Some(status),
            excerpt: None,
            next: next.as_deref(),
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
        format_args!("dx: {CODE_REPORT_FAILED}: {detail}\n{next}\n"),
    );
    if output != OutputMode::Json {
        return Ok(());
    }
    let facts = dx_output::FailureFacts {
        cause: Cause::Report.name(),
        status: None,
        excerpt: None,
        next: Some(plain_step(next)),
    };
    emit_built(
        out,
        dx_output::failure_event(CODE_REPORT_FAILED, detail, None, &facts),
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
    code: &str,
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
    code: &str,
    message: &str,
) -> i32 {
    operational_output(invocation.output, out, err, code, message)
}

#[inline]
pub fn report_dx_error(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    code: &str,
    error: &dx_error::DxError,
) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(code, error.message(), error.exit_code()),
    )
}

#[inline]
pub fn emit_startup_outcome(
    out: &mut dyn Write,
    code: &str,
    message: &str,
    exit: i32,
) -> Result<(), i32> {
    emit_failure_events(out, &Failure::new(code, message, exit))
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
    warn_low_disk(output, out, err, runner, workspace, argv)?;
    let status = runner.run(argv, workspace, env);
    bazel_exit(output, out, err, runner, workspace, argv, status)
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
        let message = format!(
            "{label} is excluded by dx.toml [scope] exclude; running it because it was named"
        );
        dx_output::write_stderr(err, format_args!("dx: {CODE_SCOPE_EXCLUDED}: {message}\n"));
        if output == OutputMode::Json {
            emit_built(
                out,
                notice_event(&NoticeEvent::warning(CODE_SCOPE_EXCLUDED, message)),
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
    if dx_process::is_ci() {
        return Ok(());
    }
    let below = disk::warn_below(env::var(WARN_BELOW_ENV).ok().as_deref());
    let Some((path, free)) =
        disk::low(&|item| runner.free_disk_bytes(item), workspace, argv, below)
    else {
        return Ok(());
    };
    let message = disk::low_message(&path, free);
    dx_output::write_stderr(err, format_args!("dx: {CODE_DISK_LOW}: {message}\n"));
    if output != OutputMode::Json {
        return Ok(());
    }
    emit_built(
        out,
        notice_event(&NoticeEvent::warning(CODE_DISK_LOW, message)),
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
    code: i32,
) -> Option<i32> {
    if code != BAZEL_LOCAL_ENVIRONMENT_EXIT {
        return None;
    }
    let (path, free) = disk::shortage(&|item| runner.free_disk_bytes(item), workspace, argv)?;
    let mut failure =
        Failure::new(CODE_DISK_FULL, &disk::full_message(code, &path, free), code).without_usage();
    failure.status = Some(code);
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
                CODE_LAUNCH_FAILED,
                &format!("failed to launch Bazel: {error}"),
            ));
        }
    };
    match status.code {
        Some(code) => Ok(code),
        None => Err(operational_output(
            output,
            out,
            err,
            CODE_BAZEL_SIGNALLED,
            "Bazel terminated by signal",
        )),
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
    let code = child_exit(output, out, err, status)?;
    match host_failure(output, out, err, runner, workspace, argv, code) {
        Some(exit) => Err(exit),
        None => Ok(code),
    }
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
            "dx: {CODE_APPLICATION_FAILED}: bazel run {label} terminated by signal {signo}\n"
        ),
    );
    report_next(err, CODE_APPLICATION_FAILED);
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

#[inline]
#[must_use]
pub const fn temp_var(os: Os) -> &'static str {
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
