#[cfg(test)]
#[path = "common_tests.rs"]
mod tests;
use crate::bazel_hint;
use crate::guidance;
use core::cell::{Cell, RefCell};
use core::fmt;
use core::fmt::Display;
use core::fmt::Formatter;
use core::str;
use core::time::Duration;
use dx_apply::{FileSystem as _, RealFileSystem};
use dx_bep::ArtifactReader;
use dx_digest::blake3 as digest;
use dx_output::{
    ActionCounts, ChangeEvent, ChangeKind, DiagnosticEvent, FindingRecord, NoticeEvent, OutputMode,
    Severity, Span, command_started, notice_event, write_event,
};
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
use std::fs;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::Path;

use std::sync::Mutex;

pub use crate::failure::{
    CODE_ANALYSIS_FAILED, CODE_APPLICATION_FAILED, CODE_BAZEL_FAILED, CODE_DISK_FULL,
    CODE_INVALID_ARGUMENTS, CODE_SERVER_CRASHED, CODE_SERVER_OUT_OF_MEMORY, CODE_TESTS_FAILED,
    Cause, Failure, emit_failure_events, report_failure,
};

pub use crate::notice_codes::*;

const OFFLINE_MARKER: &str = " (offline, cache-only)";

const FROZEN_MARKER: &str = " (frozen, no resolution changes)";

/// The reason stale source.
pub const REASON_STALE_SOURCE: &str = "stale_source";

/// The reason unreadable source.
pub const REASON_UNREADABLE_SOURCE: &str = "unreadable_source";

/// The reason invalid edits.
pub const REASON_INVALID_EDITS: &str = "invalid_edits";

/// The reason write failed.
pub const REASON_WRITE_FAILED: &str = "write_failed";

/// The reason incomplete collection.
pub const REASON_INCOMPLETE_COLLECTION: &str = "incomplete_collection";

/// The reason conflicting digests.
pub const REASON_CONFLICTING_DIGESTS: &str = "conflicting_digests";

/// The reason conflicting candidates.
pub const REASON_CONFLICTING_CANDIDATES: &str = "conflicting_candidates";

/// The reason outside scope.
pub const REASON_OUTSIDE_SCOPE: &str = "outside_scope";

/// The reason outside workspace.
pub const REASON_OUTSIDE_WORKSPACE: &str = "outside_workspace";

/// The code launch failed.
pub const CODE_LAUNCH_FAILED: &str = "launch_failed";

/// The code bazel signalled.
pub const CODE_BAZEL_SIGNALLED: &str = "bazel_signalled";

/// The code disk low.
pub const CODE_DISK_LOW: &str = "disk_low";

/// The code scope excluded.
pub const CODE_SCOPE_EXCLUDED: &str = "scope_excluded";
/// The code unreadable bep.
pub const CODE_UNREADABLE_BEP: &str = "unreadable_bep";
/// The code invalid bep.
pub const CODE_INVALID_BEP: &str = "invalid_bep";
/// The code diff failed.
pub const CODE_DIFF_FAILED: &str = "diff_failed";
/// The code report failed.
pub const CODE_REPORT_FAILED: &str = "report_failed";
/// The code collection failed.
pub const CODE_COLLECTION_FAILED: &str = "collection_failed";
/// The code verification failed.
pub const CODE_VERIFICATION_FAILED: &str = "verification_failed";
/// The code not converged.
pub const CODE_NOT_CONVERGED: &str = "not_converged";
/// The code coverage below minimum.
pub const CODE_COVERAGE_BELOW_MINIMUM: &str = "coverage_below_minimum";

/// The code no coverage collector.
pub const CODE_NO_COVERAGE_COLLECTOR: &str = "no_coverage_collector";

/// The code coverage empty.
pub const CODE_COVERAGE_EMPTY: &str = "coverage_empty";

/// The code coverage sources incomplete.
pub const CODE_COVERAGE_SOURCES_INCOMPLETE: &str = "coverage_sources_incomplete";
/// The code coverage sources.
pub const CODE_COVERAGE_SOURCES: &str = "coverage_sources";
/// The code changed line below minimum.
pub const CODE_CHANGED_LINE_BELOW_MINIMUM: &str = "changed_line_coverage_below_minimum";
/// The code changed line incomplete.
pub const CODE_CHANGED_LINE_INCOMPLETE: &str = "changed_line_coverage_incomplete";
/// The code changed line unavailable.
pub const CODE_CHANGED_LINE_UNAVAILABLE: &str = "changed_line_coverage_unavailable";
/// The code clean failed.
pub const CODE_CLEAN_FAILED: &str = "clean_failed";
/// The code clean removed.
pub const CODE_CLEAN_REMOVED: &str = "clean_removed";
/// The code lock current.
pub const CODE_LOCK_CURRENT: &str = "lock_current";
/// The code lock updated.
pub const CODE_LOCK_UPDATED: &str = "lock_updated";
/// The code lock stale.
pub const CODE_LOCK_STALE: &str = "lock_stale";
/// The code lock missing.
pub const CODE_LOCK_MISSING: &str = "lock_missing";
/// The code lock failed.
pub const CODE_LOCK_FAILED: &str = "lock_failed";
/// The code invalid result.
pub const CODE_INVALID_RESULT: &str = "invalid_result";
/// The code generation failed.
pub const CODE_GENERATION_FAILED: &str = "generation_failed";
/// The code managed commit failed.
pub const CODE_MANAGED_COMMIT_FAILED: &str = "managed_commit_failed";
/// The code managed no capability.
pub const CODE_MANAGED_NO_CAPABILITY: &str = "no_capability";
/// The code audit failed.
pub const CODE_AUDIT_FAILED: &str = "audit_failed";
/// The code update failed.
pub const CODE_UPDATE_FAILED: &str = "update_failed";
/// The code update widen failed.
pub const CODE_UPDATE_WIDEN_FAILED: &str = "update_widen_failed";
/// The code offline required.
pub const CODE_OFFLINE_REQUIRED: &str = "offline_required";
/// The code frozen locked.
pub const CODE_FROZEN_LOCKED: &str = "frozen_locked";
/// The code deploy needs human.
pub const CODE_DEPLOY_NEEDS_HUMAN: &str = "deploy_needs_human";
/// The code backend unavailable.
pub const CODE_BACKEND_UNAVAILABLE: &str = "backend_unavailable";
/// The bazel build failed.
pub const BAZEL_BUILD_FAILED: i32 = 1;
/// The bazel usage.
pub const BAZEL_USAGE: i32 = 2;
/// The bazel tests failed.
pub const BAZEL_TESTS_FAILED: i32 = 3;
/// The bazel no tests.
pub const BAZEL_NO_TESTS: i32 = 4;
/// The bazel interrupted.
pub const BAZEL_INTERRUPTED: i32 = 8;
/// The bazel out of memory.
pub const BAZEL_OUT_OF_MEMORY: i32 = 33;
/// The bazel internal error.
pub const BAZEL_INTERNAL_ERROR: i32 = 37;
const UNREADABLE_BEP_PREFIX: &str = "failed to read build events: ";
static PRESET_REWRITTEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The latched out.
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
    /// Implements exit code.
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

    /// Implements new.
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
/// The exec error.
pub enum ExecError {
    #[error("generated logical path {path:?} is absolute")]
    /// The absolute logical path.
    AbsoluteLogicalPath {
        /// Path concerned.
        path: String,
    },
    #[error("env identity key {key:?} is not a single filename")]
    /// The bad env key.
    BadEnvKey {
        /// Name of the key.
        key: String,
    },
    #[error("env identity key is empty")]
    /// The empty env key case.
    EmptyEnvKey,
    #[error("generated logical path is empty")]
    /// The empty logical path case.
    EmptyLogicalPath,
    #[error("generated logical path {path:?} escapes its generation")]
    /// The escaping logical path.
    EscapingLogicalPath {
        /// Path concerned.
        path: String,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The phase kind.
pub enum PhaseKind {
    /// The cancelled case.
    Cancelled,
    /// The clean case.
    Clean,
    /// The compile case.
    Compile,
    /// The findings case.
    Findings,
    /// The generate failed case.
    GenerateFailed,
    /// The host case.
    Host,
    /// The incomplete case.
    Incomplete,
    /// The non convergence case.
    NonConvergence,
    /// The report case.
    Report,
    /// The selection case.
    Selection,
    /// The tool case.
    Tool,
}

impl PhaseKind {
    /// Implements continues.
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

    /// Implements from bazel exit.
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

    /// Implements stop reason.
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
/// The phase effects.
pub struct PhaseEffects {
    /// The applied.
    pub applied: u64,
    /// The changes.
    pub changes: u64,
    /// The not applied.
    pub not_applied: u64,
}

impl PhaseEffects {
    /// Implements touched.
    #[inline]
    #[must_use]
    pub const fn touched(&self) -> bool {
        self.changes > 0 || self.not_applied > 0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The phase run.
pub struct PhaseRun {
    /// The code.
    pub code: i32,
    /// The effects.
    pub effects: PhaseEffects,
    /// The kind.
    pub kind: PhaseKind,
}
/// The dispatch.
pub type Dispatch<'a> = &'a dyn Fn(&Invocation, Env<'_>) -> i32;
/// The env.
pub struct Env<'a> {
    /// The actions.
    pub actions: &'a ActionTally,
    /// The audit today.
    pub audit_today: Option<&'a str>,
    /// The ci.
    pub ci: bool,
    /// The edit commit json.
    pub edit_commit_json: Option<&'a str>,
    /// The err.
    pub err: &'a mut dyn Write,
    /// The nonce.
    pub nonce: u64,
    /// The out.
    pub out: &'a mut dyn Write,
    /// The pid.
    pub pid: u32,
    /// The proc root.
    pub proc_root: &'a Path,
    /// The query runner.
    pub query_runner: &'a dyn QueryRunner,
    /// The runner.
    pub runner: &'a dyn Runner,
    /// The temp dir.
    pub temp_dir: &'a Path,
    /// The workspace.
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
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Default)]
/// The action tally.
pub struct ActionTally {
    bes_shown: Cell<bool>,
    bes_url: RefCell<Option<String>>,
    phase: RefCell<Option<ActionCounts>>,
    total: RefCell<Option<ActionCounts>>,
}
impl ActionTally {
    /// The BES results URL, when a build reported one.
    #[inline]
    pub fn bes_url(&self) -> Option<String> {
        self.bes_url.borrow().clone()
    }

    /// Implements record.
    #[inline]
    pub fn record(&self, counts: &ActionCounts) {
        for cell in [&self.phase, &self.total] {
            let mut held = cell.borrow_mut();
            let sum = held.take().unwrap_or_default() + counts.clone();
            *held = Some(sum);
        }
    }

    /// Keeps the first BES results URL a build reports.
    #[inline]
    pub fn record_bes_url(&self, url: String) {
        let mut held = self.bes_url.borrow_mut();
        if held.is_none() {
            *held = Some(url);
        }
    }

    /// The counts recorded since the last call.
    #[inline]
    pub fn take_phase(&self) -> Option<ActionCounts> {
        self.phase.borrow_mut().take()
    }

    /// The BES results URL, once: the first call after a build reported it.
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

    /// Implements total.
    #[inline]
    pub fn total(&self) -> Option<ActionCounts> {
        self.total.borrow().clone()
    }
}
#[derive(Debug, Clone, Copy)]
/// The fs artifacts.
pub struct FsArtifacts;

impl ArtifactReader for FsArtifacts {
    #[inline]
    fn read_artifact(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }
}

#[derive(Debug, Clone)]
/// The file change.
pub struct FileChange {
    /// The edits.
    pub edits: Vec<(u64, u64, String)>,
    /// The original digest.
    pub original_digest: [u8; 32],
    /// The path.
    pub path: String,
}

#[derive(Debug)]
/// The source read.
pub enum SourceRead {
    /// The bytes case.
    Bytes(Vec<u8>),
    /// The stale case.
    Stale,
    /// The unreadable case.
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The report write error.
pub struct ReportWriteError {
    /// The destination.
    pub destination: String,
    /// The reason.
    pub reason: String,
}

impl Display for ReportWriteError {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.destination, self.reason)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The app exit.
pub struct AppExit {
    /// The code.
    pub code: i32,
    /// The signal.
    pub signal: Option<i32>,
}

/// Implements stdout output code.
#[inline]
#[must_use]
pub fn stdout_output_code(error: &dx_output::OutputError) -> i32 {
    if error.is_broken_pipe() {
        broken_pipe_code()
    } else {
        operational_code()
    }
}

/// Implements emit event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn emit_event(out: &mut dyn Write, event: &serde_json::Value) -> Result<(), i32> {
    write_event(out, event).map_err(|error| stdout_output_code(&error))
}

/// Implements emit built.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements kept child.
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

/// Implements check stdout write.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_stdout_write(result: io::Result<()>) -> Result<(), i32> {
    result.map_err(|error| stdout_io_code(&error))
}

/// Implements offline summary.
#[inline]
#[must_use]
pub fn offline_summary(summary: String, offline: bool) -> String {
    if offline {
        format!("{summary}{OFFLINE_MARKER}")
    } else {
        summary
    }
}

/// Implements frozen summary.
#[inline]
#[must_use]
pub fn frozen_summary(summary: String, frozen: bool) -> String {
    if frozen {
        format!("{summary}{FROZEN_MARKER}")
    } else {
        summary
    }
}

/// Implements flush out.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn flush_out(out: &mut dyn Write) -> Result<(), i32> {
    out.flush().map_err(|error| stdout_io_code(&error))
}

/// Implements emit started.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn emit_started(invocation: &Invocation, out: &mut dyn Write) -> Result<(), i32> {
    emit_built(out, command_started(invocation.command.name(), "default"))
}

/// Implements bazel failure code.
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

/// Implements emit bazel exit.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn emit_bazel_exit(
    out: &mut dyn Write,
    code: &str,
    message: &str,
    status: i32,
) -> Result<(), i32> {
    emit_built(out, bazel_exit_event(code, message, status, "execute"))
}

/// Implements git output.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements server died.
#[inline]
#[must_use]
pub const fn server_died(code: i32) -> bool {
    code == BAZEL_OUT_OF_MEMORY || code == BAZEL_INTERNAL_ERROR
}

/// Implements windows env.
#[inline]
#[must_use]
pub fn windows_env() -> Vec<(&'static str, String)> {
    if !cfg!(windows) {
        return Vec::new();
    }
    ["SYSTEMROOT", "TEMP", "TMP", "USERPROFILE"]
        .into_iter()
        .filter_map(|key| env::var(key).ok().map(|value| (key, value)))
        .collect()
}

/// Implements read actions.
#[inline]
pub fn read_actions(bep: &Path, tally: &ActionTally) -> Option<ActionCounts> {
    if tally.bes_url().is_none()
        && let Some(url) = File::open(bep)
            .ok()
            .and_then(|file| dx_bep::collect_bes_url(BufReader::new(file)))
    {
        tally.record_bes_url(url);
    }
    let file = File::open(bep).ok()?;
    let summary = dx_bep::collect_action_summary(BufReader::new(file))?;
    let counts = ActionCounts {
        created: summary.created,
        executed: summary.executed,
        disk: summary.disk_cache_hits,
        remote: summary.remote_cache_hits,
        local: summary.local_cache_hits,
        process_kinds: summary.process_kinds,
        process_total: summary.process_total,
    };
    tally.record(&counts);
    Some(counts)
}

/// Implements print actions.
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

/// Wall time as `12.3s`, `2m14s` or `1h02m03s`.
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

/// One line for a finished phase: `phase test: 2m14s, 12 processes: 10 remote cache hit, 2 local.`.
#[must_use]
#[inline]
pub fn phase_line(label: &str, elapsed: Duration, counts: Option<&ActionCounts>) -> String {
    let processes = counts
        .and_then(ActionCounts::processes_line)
        .map(|line| format!(", {}", line.trim_end_matches('.')))
        .unwrap_or_default();
    format!("dx: phase {label}: {}{processes}", wall_time(elapsed))
}

/// Prints the BES results URL once, then the phase line, unless output is quiet or JSON.
///
/// Returns the process counts of the phase.
#[inline]
pub fn print_phase(
    output: OutputMode,
    tally: &ActionTally,
    (label, elapsed): (&str, Duration),
    err: &mut dyn Write,
) -> Option<ActionCounts> {
    let counts = tally.take_phase();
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
        "dx: {} actions, {} executed, {cached} cached",
        counts.executed.saturating_add(cached),
        counts.executed
    )
}

/// Implements bep error code.
#[inline]
#[must_use]
pub fn bep_error_code(error: &dx_error::DxError) -> &'static str {
    if error.message().starts_with(UNREADABLE_BEP_PREFIX) {
        CODE_UNREADABLE_BEP
    } else {
        CODE_INVALID_BEP
    }
}

/// Implements collect targets.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements collect output account.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn collect_output_account(
    bep: &Path,
    group: &str,
    workspace: &Path,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    collect_own_account(bep, group, workspace, &dx_bep::Foreign::default())
}

/// Implements collect own account.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn collect_own_account(
    bep: &Path,
    group: &str,
    workspace: &Path,
    foreign: &dx_bep::Foreign,
) -> Result<dx_bep::OutputAccount, dx_error::DxError> {
    own_account(&read_output_events(bep)?, group, workspace, foreign)
}

/// Implements read output events.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_output_events(bep: &Path) -> Result<dx_bep::OutputEvents, dx_error::DxError> {
    let file = File::open(bep)
        .map_err(|err| dx_error::DxError::failure(format!("{UNREADABLE_BEP_PREFIX}{err}")))?;
    Ok(dx_bep::read_output_events(BufReader::new(file)))
}

/// Implements own account.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements read verified.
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

/// Implements set field.
#[inline]
pub fn set_field(value: &mut serde_json::Value, key: &str, field: impl Into<serde_json::Value>) {
    if let Some(map) = value.as_object_mut() {
        let _unused1 = map.insert(key.to_owned(), field.into());
    }
}

/// Implements apply to bytes.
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

/// Implements findings summary.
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
        line.push_str(&format!(", {infos} info"));
    }
    line.push_str(&format!(" in {} file(s)", files.len()));
    if fixable > 0 {
        line.push_str(&format!(", {fixable} fixable with --apply"));
    }
    line
}

/// Implements text finding.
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
        line.push_str(&format!(" (not fixable: {reason})"));
    }
    if record.count > 1 {
        line.push_str(&format!(" (x{})", record.count));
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

/// Implements pre exec.
#[inline]
pub fn pre_exec(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    message: &str,
) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(CODE_INVALID_ARGUMENTS, message, pre_exec_code()),
    )
}

/// Implements refusal dx error.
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

/// Implements refusal.
#[inline]
pub fn refusal(output: OutputMode, out: &mut dyn Write, err: &mut dyn Write, message: &str) -> i32 {
    report_failure(
        output,
        out,
        err,
        &Failure::new(CODE_INVALID_ARGUMENTS, message, pre_exec_code()).without_usage(),
    )
}

/// Implements resolve failed.
#[inline]
pub fn resolve_failed(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    error: &ResolveError,
) -> i32 {
    report_failure(output, out, err, &Failure::resolve(error))
}

/// Implements bazel exit event.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn bazel_exit_event(
    code: &str,
    message: &str,
    status: i32,
    phase: &'static str,
) -> Result<serde_json::Value, dx_output::OutputError> {
    dx_output::failure_event(
        code,
        message,
        Some(phase),
        &dx_output::FailureFacts {
            cause: Cause::of(code).name(),
            status: Some(status),
            excerpt: None,
            next: None,
        },
    )
}

/// Implements report failed.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn report_failed(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    detail: &str,
) -> Result<(), i32> {
    report_failed_with_next(out, err, output, detail, None)
}

/// Implements report failed with next.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn report_failed_with_next(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    detail: &str,
    next: Option<&str>,
) -> Result<(), i32> {
    dx_output::write_stderr(err, format_args!("dx: {CODE_REPORT_FAILED}: {detail}\n"));
    let default = guidance::next_action(CODE_REPORT_FAILED);
    if let Some(next) = next.or(default) {
        dx_output::write_stderr(err, format_args!("{next}\n"));
    }
    if output != OutputMode::Json {
        return Ok(());
    }
    let facts = dx_output::FailureFacts {
        cause: Cause::Report.name(),
        status: None,
        excerpt: None,
        next: None,
    };
    emit_built(
        out,
        dx_output::failure_event(CODE_REPORT_FAILED, detail, None, &facts),
    )
}

/// Implements write report file.
///
/// # Errors
///
/// Returns an error when the operation fails.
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
            reason: format!("parent directory {parent:?} does not exist"),
        });
    }
    RealFileSystem
        .write_atomic(&target, document.as_bytes())
        .map_err(|error| ReportWriteError {
            destination: display,
            reason: error.to_string(),
        })
}

/// Implements write report document.
///
/// # Errors
///
/// Returns an error when the operation fails.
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
            }),
        Destination::File(path) => write_report_file(workspace, path, document),
    }
}

/// Implements operational output.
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

/// Implements operational.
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

/// Implements report dx error.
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

/// Implements emit startup outcome.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn emit_startup_outcome(
    out: &mut dyn Write,
    code: &str,
    message: &str,
    exit: i32,
) -> Result<(), i32> {
    emit_failure_events(out, &Failure::new(code, message, exit))
}

/// Implements run bazel output.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements run bazel watched.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements run bazel withdrawable.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements warn scope excluded.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements run bazel.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements app signalled line.
#[inline]
pub fn app_signalled_line(err: &mut dyn Write, label: &str, signo: i32) {
    dx_output::write_stderr(
        err,
        format_args!("dx: application_failed: bazel run {label} terminated by signal {signo}\n"),
    );
}

/// Implements app exited line.
#[inline]
pub fn app_exited_line(err: &mut dyn Write, label: &str, code: i32) {
    dx_output::write_stderr(err, format_args!("dx: {label} exited {code}\n"));
}

/// Implements run bazel app.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements run bazel app withdrawable.
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Implements change event for.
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

/// Implements remove scratch.
#[inline]
pub fn remove_scratch(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tracing::info!(%error, path = %path.display(), "cannot remove scratch file"),
    }
}

/// Implements temp var.
#[inline]
#[must_use]
pub const fn temp_var() -> &'static str {
    if cfg!(windows) {
        "TMP or TEMP"
    } else {
        "TMPDIR"
    }
}

#[must_use]
/// Implements temp path not utf8.
#[inline]
pub fn temp_path_not_utf8() -> String {
    format!(
        "temporary event path is not UTF-8; set {} to a directory with a UTF-8 path",
        temp_var()
    )
}

/// Implements record preset rewritten.
#[inline]
pub fn record_preset_rewritten(paths: impl IntoIterator<Item = String>) {
    if let Ok(mut list) = PRESET_REWRITTEN.lock() {
        list.extend(paths);
    }
}

/// Implements preset rewritten.
#[inline]
pub fn preset_rewritten() -> Vec<String> {
    PRESET_REWRITTEN
        .lock()
        .map(|list| list.clone())
        .unwrap_or_default()
}
