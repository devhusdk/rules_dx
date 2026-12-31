#[cfg(test)]
extern crate alloc;

pub mod accept;
mod accept_command;
pub mod pass;
mod relay;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use core::{mem, slice};
use dx_adopt::dependency_sets::load as load_sets;
use dx_adopt::{FileSnapshot, SourceTree, lock_inputs, resolver_sets};
use dx_conventional as conventional;
use dx_conventional::LOG_ARGS;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    ActionTally, BAZEL_TESTS_FAILED, Env, LatchedOut, PhaseEffects, PhaseKind, PhaseRun,
    check_stdout_write, emit_built, emit_event, kept_child, last_stderr_line, pre_exec,
    print_phase, remove_scratch, report_write_failed, write_report_file,
};
use dx_exec_core::failure::{Failure, error_event_of, report_problems};
use dx_exec_core::guidance::fix_hint;
use dx_exec_core::lock_files::LockFilesError;
use dx_exec_core::mixed_sets::mixed_sets;
use dx_exec_generate::execute_generate_phase;
use dx_exec_quality::check_build::UmbrellaChecks;
use dx_exec_quality::{execute_quality_phase, guard_build_output, report_committed_unchecked};
use dx_exec_workflow::FinishedTests;
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, PhaseWall, command_finished, command_started,
    error_event, nest_phase_event, notice_event, quality_started, read_event, report_event,
    with_correlation, write_event,
};
use dx_plan::args::{Command, Invocation, ReportRequest, UmbrellaRequest};
use dx_plan::plan::spec;
use dx_plan::reports::{StandardFormat, plan_reports};
use dx_plan::resolve::base::{BaseError, base_commit};
use dx_plan::resolve::shallow_clone;
use dx_plan::resolve::{MemoizedGraphQuery, QueryRunner};
use dx_process::{Runner, operational_code};
use dx_process_core::capture::run_git;
use dx_process_core::interrupted;
use dx_sarif::Sarif;
use relay::{Relay, Tee};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const UMBRELLA_PHASES: [Command; 4] = [
    Command::Generate,
    Command::Format,
    Command::Lint,
    Command::Typecheck,
];
const RERUN_FORMAT: &str = "rerun/format";
const RERUN_GENERATE: &str = "rerun/generate";
const SHARED_BUILD: &str = "build";
const SARIF_SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";
const SARIF_VERSION: &str = "2.1.0";
const ANALYSIS_KEEPING_HEAP_BYTES: u64 = 8_500_000_000;
const ANALYSIS_HEAP_BASE_BYTES: u64 = 1_500_000_000;
const ANALYSIS_HEAP_BYTES_PER_TARGET: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhaseState {
    Executed,
    Failed,
    Planned,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CaptureState {
    Absent,
    Collected(Value),
    Malformed,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PhaseCapture {
    path: PathBuf,
    state: CaptureState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PhaseOutcome {
    capture: Option<PhaseCapture>,
    kind: Option<PhaseKind>,
    label: &'static str,
    phase: Command,
    state: PhaseState,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct PhaseCollector {
    phases: Vec<PhaseOutcome>,
    skip_cause: String,
}

impl PhaseCollector {
    fn cleanup(&self) {
        for phase in &self.phases {
            if let Some(capture) = phase.capture.as_ref() {
                remove_scratch(&capture.path);
            }
        }
    }

    fn collect(&mut self) {
        for phase in &mut self.phases {
            if !matches!(phase.state, PhaseState::Executed | PhaseState::Failed) {
                continue;
            }
            let Some(capture) = phase.capture.as_mut() else {
                continue;
            };
            capture.state = match fs::read(&capture.path) {
                Err(error) if error.kind() == ErrorKind::NotFound => CaptureState::Absent,
                Err(error) => {
                    tracing::info!(%error, path = %capture.path.display(), "cannot read sarif capture");
                    CaptureState::Unreadable
                }
                Ok(bytes) => match parse_capture(&bytes) {
                    Ok(document) => CaptureState::Collected(document),
                    Err(state) => state,
                },
            };
        }
    }

    fn collection_failures(&self) -> Vec<(&'static str, &'static str)> {
        self.phases
            .iter()
            .filter_map(|phase| {
                let capture = phase.capture.as_ref()?;
                let owed = match phase.state {
                    PhaseState::Executed => true,
                    PhaseState::Failed if Self::is_findings(phase) => true,
                    PhaseState::Failed => capture.state != CaptureState::Absent,
                    PhaseState::Planned | PhaseState::Skipped => false,
                };
                if !owed {
                    return None;
                }
                Some((phase.label, capture_reason(capture)?))
            })
            .collect()
    }

    fn complete(&self) -> bool {
        self.reasons().is_empty()
    }

    fn document(&self) -> String {
        let mut runs: Vec<Value> = Vec::new();
        let mut schema = json!(SARIF_SCHEMA);
        let mut version = json!(SARIF_VERSION);
        let mut first = true;
        for phase in &self.phases {
            let Some(CaptureState::Collected(document)) =
                phase.capture.as_ref().map(|capture| &capture.state)
            else {
                continue;
            };
            if first {
                schema = document
                    .get("$schema")
                    .cloned()
                    .unwrap_or_else(|| json!(SARIF_SCHEMA));
                version = document
                    .get("version")
                    .cloned()
                    .unwrap_or_else(|| json!(SARIF_VERSION));
                first = false;
            }
            if let Some(Value::Array(phase_runs)) = document.get("runs") {
                runs.extend(phase_runs.iter().cloned());
            }
        }
        json!({
            "version": version,
            "$schema": schema,
            "runs": runs,
        })
        .to_string()
    }

    fn is_findings(phase: &PhaseOutcome) -> bool {
        phase.kind == Some(PhaseKind::Findings)
    }

    fn plan(&mut self, phase: Command, label: &'static str) {
        self.plan_at(self.phases.len(), phase, label);
    }

    fn plan_at(&mut self, index: usize, phase: Command, label: &'static str) {
        self.phases.insert(
            index,
            PhaseOutcome {
                capture: None,
                kind: None,
                label,
                phase,
                state: PhaseState::Planned,
            },
        );
    }

    fn reasons(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        for phase in &self.phases {
            let name = phase.label;
            if phase.state == PhaseState::Failed {
                let findings = Self::is_findings(phase);
                if !findings {
                    reasons.push(format!("{name} failed"));
                }
                if let Some(reason) = phase
                    .capture
                    .as_ref()
                    .filter(|capture| findings || capture.state != CaptureState::Absent)
                    .and_then(capture_reason)
                {
                    reasons.push(format!("{name} {reason}"));
                }
                continue;
            }
            if phase.state != PhaseState::Executed {
                reasons.push(format!("{name} skipped"));
                continue;
            }
            if let Some(reason) = phase.capture.as_ref().and_then(capture_reason) {
                reasons.push(format!("{name} {reason}"));
            }
        }
        reasons
    }

    fn record_exit(&mut self, index: usize, code: i32, kind: PhaseKind) {
        if let Some(running) = self.phases.get_mut(index) {
            running.kind = Some(kind);
            running.state = if code == 0i32 {
                PhaseState::Executed
            } else {
                PhaseState::Failed
            };
        }
    }

    fn require_capture(&mut self, index: usize, path: PathBuf) {
        if let Some(running) = self.phases.get_mut(index) {
            running.capture = Some(PhaseCapture {
                path,
                state: CaptureState::Absent,
            });
        }
    }

    fn skip_remaining(&mut self, cause: String) {
        self.skip_cause = cause;
        for phase in &mut self.phases {
            if phase.state == PhaseState::Planned {
                phase.state = PhaseState::Skipped;
            }
        }
    }

    fn skipped(&self) -> Vec<&'static str> {
        self.phases
            .iter()
            .filter(|phase| phase.state == PhaseState::Skipped)
            .map(|phase| phase.label)
            .collect()
    }

    fn summary(&self) -> String {
        let parts: Vec<String> = self
            .phases
            .iter()
            .map(|phase| {
                let word = match (phase.state, phase.kind) {
                    (PhaseState::Skipped | PhaseState::Planned, _) => "skipped",
                    (_, Some(PhaseKind::Clean)) => "clean",
                    (_, Some(PhaseKind::Findings)) => "findings",
                    _ => "failed",
                };
                format!("{} {word}", phase.label)
            })
            .collect();
        parts.join(", ")
    }

    fn with_findings(&self) -> Vec<&'static str> {
        self.phases
            .iter()
            .filter(|phase| Self::is_findings(phase))
            .map(|phase| phase.label)
            .collect()
    }
}

struct Buffered {
    ended: Option<i32>,
    err: Vec<u8>,
    out: Vec<u8>,
    readable: bool,
}

impl Buffered {
    fn forward(
        &mut self,
        output: OutputMode,
        command: &str,
        phase: &str,
        streams: (&[u8], &[u8]),
        code: i32,
    ) {
        let forwarded = forward_phase(
            &mut self.out,
            &mut self.err,
            output,
            (command, "check"),
            phase,
            streams,
            code,
        );
        if let Ok(readable) = forwarded {
            self.readable &= readable;
            return;
        }
        self.readable = false;
        let message = format!("{phase} events could not be forwarded");
        report_problems(
            &mut self.err,
            ErrorCode::CollectionFailed,
            slice::from_ref(&message),
        );
        self.ended =
            announce_collection_failure(&mut self.out, output, command, phase, &message).err();
    }

    const fn new() -> Self {
        Self {
            ended: None,
            err: Vec::new(),
            out: Vec::new(),
            readable: true,
        }
    }
}

struct Verification {
    apply_failed: Vec<&'static str>,
    buffered: Buffered,
    failed_phase: Option<&'static str>,
    skipped: Vec<&'static str>,
    verified: Vec<&'static str>,
}

#[derive(Clone, Copy)]
struct VerifyContext<'input> {
    actions: &'input ActionTally,
    audit_today: Option<&'input str>,
    ci: bool,
    edit_commit_json: Option<&'input str>,
    nonce: u64,
    pid: u32,
    proc_root: &'input Path,
    query_runner: &'input dyn QueryRunner,
    runner: &'input dyn Runner,
    temp_dir: &'input Path,
    tree: &'input SourceTree,
    workspace: &'input Path,
}

impl<'input> VerifyContext<'input> {
    fn env<'env>(self, out: &'env mut dyn Write, err: &'env mut dyn Write) -> Env<'env>
    where
        'input: 'env,
    {
        Env {
            workspace: self.workspace,
            runner: self.runner,
            query_runner: self.query_runner,
            temp_dir: self.temp_dir,
            tree: self.tree,
            pid: self.pid,
            nonce: self.nonce,
            out,
            err,
            ci: self.ci,
            audit_today: self.audit_today,
            actions: self.actions,
            proc_root: self.proc_root,
            edit_commit_json: self.edit_commit_json,
        }
    }

    fn following(self, phases: usize) -> Self {
        Self {
            nonce: self
                .nonce
                .wrapping_add(u64::try_from(phases).unwrap_or(u64::MAX)),
            ..self
        }
    }
}

struct Base<'input> {
    actions: &'input ActionTally,
    audit_today: Option<&'input str>,
    ci: bool,
    command: &'static str,
    edit_commit_json: Option<&'input str>,
    fix_apply: bool,
    fork_point: &'input Result<String, BaseError>,
    mode: &'static str,
    nonce: u64,
    pid: u32,
    proc_root: &'input Path,
    query_runner: &'input dyn QueryRunner,
    request: &'input UmbrellaRequest,
    runner: &'input dyn Runner,
    temp_dir: &'input Path,
    tree: &'input SourceTree,
    workspace: &'input Path,
}

impl Base<'_> {
    fn env<'other>(
        &'other self,
        nonce: u64,
        out: &'other mut dyn Write,
        err: &'other mut dyn Write,
    ) -> Env<'other> {
        self.verify_context(nonce).env(out, err)
    }

    fn verify_context(&self, nonce: u64) -> VerifyContext<'_> {
        VerifyContext {
            actions: self.actions,
            audit_today: self.audit_today,
            ci: self.ci,
            edit_commit_json: self.edit_commit_json,
            nonce,
            pid: self.pid,
            proc_root: self.proc_root,
            query_runner: self.query_runner,
            runner: self.runner,
            temp_dir: self.temp_dir,
            tree: self.tree,
            workspace: self.workspace,
        }
    }
}

struct Run {
    collector: PhaseCollector,
    draining: bool,
    failed_code: Option<i32>,
    failed_phases: Vec<(Command, &'static str)>,
    format_stale: bool,
    generate_clean: bool,
    index: usize,
    last_touched: Option<usize>,
    phases: Vec<(Command, &'static str)>,
    proposed: bool,
    quality_applied: bool,
    reports_ok: bool,
    shared: UmbrellaChecks,
    skip_cause: String,
    stdout_exit: Option<i32>,
    stop_code: Option<i32>,
    walls: Vec<PhaseWall>,
}

enum Step {
    Exit(i32),
    Next,
    Stop,
}

impl Run {
    fn new(request: &UmbrellaRequest) -> Self {
        let mut phases: Vec<(Command, &'static str)> = UMBRELLA_PHASES
            .iter()
            .map(|phase| (*phase, phase.name()))
            .collect();
        phases.extend(
            request
                .tests
                .iter()
                .map(|tests| (tests.command, tests.command.name())),
        );
        let mut collector = PhaseCollector::default();
        for &(phase, label) in &phases {
            collector.plan(phase, label);
        }
        Self {
            collector,
            draining: false,
            failed_code: None,
            failed_phases: Vec::new(),
            format_stale: false,
            generate_clean: false,
            index: 0,
            last_touched: None,
            phases,
            proposed: false,
            quality_applied: false,
            reports_ok: true,
            shared: UmbrellaChecks::new(request),
            skip_cause: String::from("an earlier phase failed"),
            stdout_exit: None,
            stop_code: None,
            walls: Vec::new(),
        }
    }

    fn on_failure(
        &mut self,
        fix_apply: bool,
        (phase, label): (Command, &'static str),
        code: i32,
        kind: PhaseKind,
        build_finished: bool,
    ) -> Option<Step> {
        let failed_rerun = kind == PhaseKind::GenerateFailed && label == RERUN_GENERATE;
        if !kind.continues(fix_apply) && !failed_rerun {
            if !self.draining && self.stop_code.is_none() {
                self.stop_code = Some(code);
                self.skip_cause = stop_cause(label, kind, build_finished);
            }
            if kind == PhaseKind::Compile && (self.format_stale || self.rerun_due(fix_apply)) {
                self.collector.skip_remaining(self.skip_cause.clone());
                self.index = self.phases.len();
                if self.format_due() {
                    self.plan_format();
                } else {
                    self.plan_generate();
                }
                return Some(Step::Next);
            }
            if self.next_reads_stopped_build() {
                self.draining = true;
                return None;
            }
            return Some(Step::Stop);
        }
        let _first = self.failed_code.get_or_insert(code);
        self.failed_phases.push((phase, label));
        None
    }

    fn next_reads_stopped_build(&self) -> bool {
        self.phases
            .get(self.index)
            .is_some_and(|&(phase, _)| self.shared.holds_stopped(phase))
    }

    fn format_due(&self) -> bool {
        self.format_stale
            && !self
                .phases
                .iter()
                .skip(self.index)
                .any(|&(phase, _)| matches!(phase, Command::Lint | Command::Typecheck))
    }

    fn plan_format(&mut self) {
        self.format_stale = false;
        self.plan_next(Command::Format, RERUN_FORMAT);
    }

    fn plan_generate(&mut self) {
        self.quality_applied = false;
        self.plan_next(Command::Generate, RERUN_GENERATE);
    }

    fn plan_next(&mut self, phase: Command, label: &'static str) {
        self.phases.insert(self.index, (phase, label));
        self.collector.plan_at(self.index, phase, label);
    }

    fn planned_through(&self, index: usize) -> usize {
        self.phases
            .iter()
            .take(index.saturating_add(1))
            .filter(|&&(phase, label)| label == phase.name())
            .count()
            .saturating_sub(1)
    }

    const fn rerun_due(&self, fix_apply: bool) -> bool {
        fix_apply && self.generate_clean && self.quality_applied
    }
}

const fn capture_reason(capture: &PhaseCapture) -> Option<&'static str> {
    match capture.state {
        CaptureState::Absent => Some("wrote no sarif capture"),
        CaptureState::Unreadable => Some("sarif capture is unreadable"),
        CaptureState::Malformed => Some("sarif capture is malformed"),
        CaptureState::Collected(_) => None,
    }
}

fn parse_capture(bytes: &[u8]) -> Result<Value, CaptureState> {
    let document: Value = serde_json::from_slice(bytes).map_err(|error| malformed(&error))?;
    if !matches!(document.get("runs"), Some(&Value::Array(_))) {
        return Err(CaptureState::Malformed);
    }
    drop(serde_json::from_slice::<Sarif>(bytes).map_err(|error| malformed(&error))?);
    Ok(document)
}

fn malformed(error: &serde_json::Error) -> CaptureState {
    tracing::info!(%error, "sarif capture is malformed");
    CaptureState::Malformed
}

fn phase_correlation(command: &str, phase: &str) -> String {
    format!("{command}/{phase}")
}

fn selection_stop_message(phase: &str, code: i32, phase_err: &[u8]) -> String {
    format!(
        "{phase} rejected its scope or configuration (exit {code}) without saying why; \
         last stderr line: {}; pass a Bazel label or package such as //pkg",
        last_stderr_line(phase_err)
    )
}

fn explain_selection_stop(
    output: OutputMode,
    phase: &str,
    code: i32,
    streams: (&mut Vec<u8>, &mut Vec<u8>),
) {
    let (phase_out, phase_err) = streams;
    let name_of = |line: &[u8]| {
        let event = serde_json::from_slice::<Value>(line).ok()?;
        event
            .get("event")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if output == OutputMode::Json
        && phase_out
            .split(|byte| *byte == b'\n')
            .any(|line| name_of(line).as_deref() == Some("error"))
    {
        return;
    }
    let message = selection_stop_message(phase, code, phase_err);
    if output != OutputMode::Json {
        if !phase_err.is_empty() {
            return;
        }
        report_problems(phase_err, ErrorCode::InvalidScope, &[message]);
        return;
    }
    let Ok(event) = error_event(ErrorCode::InvalidScope, &message, None, None, Some(phase)) else {
        return;
    };
    let mut line = Vec::new();
    if write_event(&mut line, &event).is_err() {
        return;
    }
    let lines: Vec<&[u8]> = phase_out
        .split(|byte| *byte == b'\n')
        .filter(|candidate| !candidate.is_empty())
        .collect();
    let closing = lines.last().is_some_and(|last| {
        matches!(
            name_of(last).as_deref(),
            Some("phase_finished" | "command_finished")
        )
    });
    let keep = if closing {
        lines.len() - 1
    } else {
        lines.len()
    };
    let mut rebuilt = Vec::new();
    for (index, existing) in lines.iter().enumerate() {
        if index == keep {
            rebuilt.extend_from_slice(&line);
        }
        rebuilt.extend_from_slice(existing);
        rebuilt.push(b'\n');
    }
    if keep == lines.len() {
        rebuilt.extend_from_slice(&line);
    }
    *phase_out = rebuilt;
}

fn forward_phase(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    (command, mode): (&str, &str),
    phase: &str,
    streams: (&[u8], &[u8]),
    code: i32,
) -> Result<bool, i32> {
    let (phase_out, phase_err) = streams;
    if output != OutputMode::Json {
        check_stdout_write(out.write_all(phase_out))?;
        check_stdout_write(err.write_all(phase_err))?;
        return Ok(true);
    }
    check_stdout_write(err.write_all(phase_err))?;
    let correlation = phase_correlation(command, phase);
    let nest = |built: Result<Value, dx_output::OutputError>| {
        let event = built?;
        nest_phase_event(event, command, phase, &correlation)
    };
    let mut readable = true;
    let mut started = false;
    let mut finished = false;
    for line in phase_out.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        let nested = nest(
            core::str::from_utf8(line)
                .map_err(|error| {
                    tracing::info!(%error, "phase stdout line is not UTF-8");
                    dx_output::OutputError::NotAnEvent
                })
                .and_then(read_event),
        );
        let Ok(event) = nested else {
            readable = false;
            continue;
        };
        let name = event.get("event").and_then(Value::as_str);
        if !started && name != Some("phase_started") {
            emit_built(out, nest(command_started(phase, mode)))?;
        }
        started = true;
        finished |= name == Some("phase_finished");
        emit_event(out, &event)?;
    }
    if !started {
        emit_built(out, nest(command_started(phase, mode)))?;
    }
    if !readable {
        let message = format!("{phase} wrote an unreadable event");
        report_problems(err, ErrorCode::CollectionFailed, slice::from_ref(&message));
        emit_built(
            out,
            error_event(
                ErrorCode::CollectionFailed,
                &message,
                None,
                None,
                Some(phase),
            )
            .and_then(|event| with_correlation(event, &correlation)),
        )?;
    }
    if !finished {
        emit_built(
            out,
            nest_phase_event(
                command_finished(code, &FinishedCounts::default()),
                command,
                phase,
                &correlation,
            ),
        )?;
    }
    Ok(readable)
}

fn correlated(
    built: Result<Value, dx_output::OutputError>,
    command: &str,
    phase: &str,
) -> Result<Value, dx_output::OutputError> {
    built.map(|event| {
        with_correlation(event.clone(), &phase_correlation(command, phase)).unwrap_or(event)
    })
}

fn announce_outcome(
    out: &mut dyn Write,
    output: OutputMode,
    command: &str,
    collector: &PhaseCollector,
    collection_failures: &[(&'static str, String)],
) -> Result<(), i32> {
    for phase in collector.with_findings() {
        announce_findings(out, output, command, phase)?;
    }
    for phase in collector.skipped() {
        announce_skip(out, output, command, phase, &collector.skip_cause)?;
    }
    for &(phase, ref message) in collection_failures {
        announce_collection_failure(out, output, command, phase, message)?;
    }
    Ok(())
}

fn announce_skip(
    out: &mut dyn Write,
    output: OutputMode,
    command: &str,
    phase: &str,
    cause: &str,
) -> Result<(), i32> {
    if output != OutputMode::Json {
        return Ok(());
    }
    let notice = NoticeEvent {
        related_command: Some(command.to_owned()),
        ..NoticeEvent::warning(
            NoticeCode::UmbrellaPhaseSkipped,
            format!("{phase} skipped after {cause}"),
        )
    };
    emit_built(out, correlated(notice_event(&notice), command, phase))
}

fn announce_findings(
    out: &mut dyn Write,
    output: OutputMode,
    command: &str,
    phase: &str,
) -> Result<(), i32> {
    if output != OutputMode::Json {
        return Ok(());
    }
    let notice = NoticeEvent {
        related_command: Some(command.to_owned()),
        ..NoticeEvent::warning(
            NoticeCode::UmbrellaPhaseFindings,
            format!("{phase} reported findings"),
        )
    };
    emit_built(out, correlated(notice_event(&notice), command, phase))
}

fn announce_collection_failure(
    out: &mut dyn Write,
    output: OutputMode,
    command: &str,
    phase: &str,
    message: &str,
) -> Result<(), i32> {
    if output != OutputMode::Json {
        return Ok(());
    }
    emit_built(
        out,
        correlated(
            error_event(
                ErrorCode::CollectionFailed,
                message,
                None,
                None,
                Some(phase),
            ),
            command,
            phase,
        ),
    )
}

fn tests_in(request: &UmbrellaRequest, phase: Command) -> Option<&Invocation> {
    request
        .tests
        .as_deref()
        .filter(|tests| tests.command == phase)
}

fn execute_test_phase(test: &Invocation, env: Env<'_>, shared: &mut UmbrellaChecks) -> PhaseRun {
    let (code, complete, host) = match shared.take_tests() {
        Some(tests) => dx_exec_workflow::report_finished_tests(
            test,
            env,
            FinishedTests {
                bep: tests.events.path(),
                code: tests.code,
                foreign: &tests.foreign,
                started: tests.started,
                stopped: tests.stopped,
            },
        ),
        None if shared.testless(test) => dx_exec_workflow::report_known_no_tests(test, env),
        None => dx_exec_workflow::execute_workflow_phase(test, env),
    };
    PhaseRun {
        code,
        kind: test_phase_kind(code, complete, host),
        effects: PhaseEffects::default(),
    }
}

fn test_phase_kind(code: i32, complete: bool, host: bool) -> PhaseKind {
    if host && code != 0i32 {
        return PhaseKind::Host;
    }
    PhaseKind::from_bazel_exit(code, code == BAZEL_TESTS_FAILED && complete)
}

fn verify_phase(
    request: &UmbrellaRequest,
    context: VerifyContext<'_>,
    phase: Command,
    shared: &mut UmbrellaChecks,
    (out, err): (&mut Vec<u8>, &mut Vec<u8>),
) -> PhaseRun {
    let env = context.env(out, err);
    if phase == Command::Generate {
        return execute_generate_phase(&request.verify_generate_request(), env);
    }
    match request.verify_quality_request(phase) {
        Ok(phase_request) => execute_quality_phase(&phase_request, env, Some(shared)),
        Err(message) => PhaseRun {
            code: pre_exec(request.common.output, env.out, env.err, message.message()),
            kind: PhaseKind::Selection,
            effects: PhaseEffects::default(),
        },
    }
}

fn verify_fix(
    request: &UmbrellaRequest,
    context: VerifyContext<'_>,
    through: usize,
    failed_during_apply: &[(Command, &'static str)],
) -> Verification {
    let mut outcome = Verification {
        apply_failed: failed_during_apply.iter().map(|&(_, name)| name).collect(),
        buffered: Buffered::new(),
        failed_phase: None,
        skipped: Vec::new(),
        verified: Vec::new(),
    };
    let phases: Vec<(usize, Command)> = UMBRELLA_PHASES
        .into_iter()
        .enumerate()
        .take(through.saturating_add(1))
        .filter(|(_, phase)| {
            !failed_during_apply
                .iter()
                .any(|(failed, _)| failed == phase)
        })
        .collect();
    let quality: Vec<Command> = phases.iter().map(|&(_, phase)| phase).collect();
    let mut shared = UmbrellaChecks::verifying(request, &quality);
    for (index, phase) in phases {
        if outcome.failed_phase.is_some() {
            outcome.skipped.push(phase.name());
            continue;
        }
        outcome.verified.push(phase.name());
        let mut phase_out = Vec::new();
        let mut phase_err = Vec::new();
        let ran = verify_phase(
            request,
            context.following(index),
            phase,
            &mut shared,
            (&mut phase_out, &mut phase_err),
        );
        outcome.buffered.forward(
            request.common.output,
            request.command.name(),
            &format!("verify/{}", phase.name()),
            (&phase_out, &phase_err),
            ran.code,
        );
        if outcome.buffered.ended.is_some() {
            break;
        }
        if ran.code != 0i32 {
            outcome.failed_phase = Some(phase.name());
        }
    }
    outcome
}

fn deliver_verification(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    command: &str,
    verification: &Verification,
) -> Result<(), i32> {
    let partial = !verification.apply_failed.is_empty() && !verification.verified.is_empty();
    if verification.failed_phase.is_none() && verification.buffered.readable && !partial {
        return Ok(());
    }
    check_stdout_write(out.write_all(&verification.buffered.out))?;
    check_stdout_write(err.write_all(&verification.buffered.err))?;
    if let Some(exit) = verification.buffered.ended {
        return Err(exit);
    }
    if let Some(failed) = verification.failed_phase {
        announce_verification_failure(out, err, output, command, failed, &verification.skipped)?;
    } else if partial {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: verification passed after apply for {}; not re-checked, failed during apply: {}\n",
                verification.verified.join(", "),
                verification.apply_failed.join(", ")
            ),
        );
    }
    Ok(())
}

fn announce_verification_failure(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    command: &str,
    phase: &str,
    skipped: &[&str],
) -> Result<(), i32> {
    let message = if skipped.is_empty() {
        format!("{phase} failed verification after apply")
    } else {
        format!(
            "{phase} failed verification after apply; verification skipped for {}",
            skipped.join(", ")
        )
    };
    report_problems(
        err,
        ErrorCode::VerificationFailed,
        slice::from_ref(&message),
    );
    if output != OutputMode::Json {
        return Ok(());
    }
    emit_built(
        out,
        correlated(
            error_event(
                ErrorCode::VerificationFailed,
                &message,
                None,
                None,
                Some(phase),
            ),
            command,
            phase,
        ),
    )
}

fn announce_report(
    out: &mut dyn Write,
    err: &mut dyn Write,
    output: OutputMode,
    format: &str,
    destination: &str,
    complete: bool,
    reasons: &[String],
) -> Result<(), i32> {
    let note = if complete {
        format!("Wrote {format} report to {destination}.")
    } else {
        format!(
            "Wrote {format} report to {destination} (incomplete: {}).",
            reasons.join(", ")
        )
    };
    if output == OutputMode::Json {
        emit_built(out, report_event(format, destination, complete))?;
    } else if matches!(output, OutputMode::Text { quiet: _quiet }) {
        check_stdout_write(writeln!(out, "{note}"))?;
    } else if output == OutputMode::Diff {
        check_stdout_write(writeln!(err, "{note}"))?;
    }
    Ok(())
}

fn heap_keeps_analysis(query: &dyn QueryRunner, workspace: &Path, startup: &[String]) -> bool {
    let mut argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Info, startup);
    argv.push("max-heap-size".to_owned());
    query
        .run_info(&argv, workspace)
        .ok()
        .filter(|result| result.code == Some(0i32))
        .and_then(|result| bazel_bytes(String::from_utf8_lossy(&result.stdout).trim()))
        .is_some_and(|heap| {
            heap >= ANALYSIS_KEEPING_HEAP_BYTES
                || target_count(query, workspace, startup)
                    .is_some_and(|targets| heap >= analysis_heap_bytes(targets))
        })
}

fn target_count(query: &dyn QueryRunner, workspace: &Path, startup: &[String]) -> Option<u64> {
    let mut argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Query, startup);
    argv.extend(["--output=label", "--", "//..."].map(str::to_owned));
    let result = query
        .run_query(&argv, workspace)
        .ok()
        .filter(|result| result.code == Some(0i32))?;
    u64::try_from(String::from_utf8_lossy(&result.stdout).lines().count()).ok()
}

fn analysis_heap_bytes(targets: u64) -> u64 {
    ANALYSIS_HEAP_BYTES_PER_TARGET
        .saturating_mul(targets)
        .saturating_add(ANALYSIS_HEAP_BASE_BYTES)
}

fn bazel_bytes(text: &str) -> Option<u64> {
    let (digits, scale) = [
        ("GB", 1_000_000_000u64),
        ("MB", 1_000_000),
        ("KB", 1_000),
        ("B", 1),
    ]
    .into_iter()
    .find_map(|(unit, scale)| text.strip_suffix(unit).map(|digits| (digits, scale)))?;
    digits.parse::<u64>().ok()?.checked_mul(scale)
}

fn umbrella_requests(
    invocation: &Invocation,
) -> Result<(UmbrellaRequest, Option<UmbrellaRequest>), dx_error::DxError> {
    let request = invocation.umbrella_request()?;
    if !invocation.whole_repo() {
        return Ok((request, None));
    }
    let mut discarding = invocation.clone();
    discarding.discard_analysis_state();
    let mut discarding = discarding.umbrella_request()?;
    discarding
        .generate_bazel_options
        .clone_from(&request.generate_bazel_options);
    Ok((request, Some(discarding)))
}

#[must_use]
#[inline]
pub fn execute_umbrella(invocation: &Invocation, env: Env<'_>) -> i32 {
    let (request, discarding) = match umbrella_requests(invocation) {
        Ok(requests) => requests,
        Err(message) => {
            let Env { out, err, .. } = env;
            return pre_exec(invocation.output, out, err, message.message());
        }
    };
    execute_umbrella_request(&request, discarding.as_ref(), env)
}

fn execute_umbrella_request(
    request: &UmbrellaRequest,
    discarding: Option<&UmbrellaRequest>,
    env: Env<'_>,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        tree,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        actions,
        proc_root,
        edit_commit_json,
    } = env;
    let mut latched = LatchedOut::new(out);
    let code = run_umbrella(
        request,
        discarding,
        Env {
            workspace,
            runner,
            query_runner,
            temp_dir,
            tree,
            pid,
            nonce,
            out: &mut latched,
            err,
            ci,
            audit_today,
            actions,
            proc_root,
            edit_commit_json,
        },
    );
    latched.exit_code(code)
}

fn preflight(base: &Base<'_>, out: &mut dyn Write, err: &mut dyn Write) -> Option<i32> {
    let request = base.request;
    if let Err(error) = plan_reports(
        base.workspace,
        request.command,
        &request.common.reports,
        &request.common.output,
    ) {
        return Some(pre_exec(
            request.common.output,
            out,
            err,
            &error.to_string(),
        ));
    }
    for report in &request.common.reports {
        if report.destination == "-" {
            return Some(pre_exec(
                request.common.output,
                out,
                err,
                &format!(
                    "option \"--report={}={}\" is not supported by dx {}: phases share one stdout document",
                    report.format, report.destination, base.command,
                ),
            ));
        }
    }
    let committed_unchecked = match guard_build_output(
        base.tree,
        base.fork_point.as_deref(),
        request.common.output,
        out,
        err,
    ) {
        Ok(note) => note,
        Err(exit) => return Some(exit),
    };
    if request.common.output == OutputMode::Json
        && let Err(exit) = emit_built(
            out,
            quality_started(base.command, base.mode, request.unsafe_fixes),
        )
    {
        return Some(exit);
    }
    report_committed_unchecked(
        committed_unchecked.as_deref(),
        base.command,
        request.common.output,
        out,
        err,
    )
    .err()
}

fn capture_reports(
    base: &Base<'_>,
    phase: Command,
    phase_nonce: u64,
) -> Option<(Vec<ReportRequest>, Option<PathBuf>)> {
    let accepted = base.request.common.reports.iter().find(|report| {
        !matches!(phase, Command::Test | Command::Coverage)
            && spec(phase).accepts_report(&report.format)
    });
    let Some(report) = accepted else {
        return Some((Vec::new(), None));
    };
    let capture = base.temp_dir.join(format!(
        "umbrella-{}-{}-{phase_nonce}.sarif",
        phase.name(),
        base.pid
    ));
    let capture_text = capture.to_str()?.to_owned();
    let request = ReportRequest {
        destination: capture_text,
        format: report.format.clone(),
    };
    Some((vec![request], Some(capture)))
}

fn execute_phase(
    base: &Base<'_>,
    phase: Command,
    phase_nonce: u64,
    phase_reports: Vec<ReportRequest>,
    phase_out: &mut dyn Write,
    phase_err: &mut dyn Write,
    shared: &mut UmbrellaChecks,
) -> PhaseRun {
    let request = base.request;
    let phase_env = base.env(phase_nonce, phase_out, phase_err);
    if phase == Command::Generate {
        let generate = request.phase_generate_request(phase_reports);
        execute_generate_phase(&generate, phase_env)
    } else if let Some(test) = tests_in(request, phase) {
        execute_test_phase(test, phase_env, shared)
    } else {
        match request.phase_quality_request(phase, phase_reports) {
            Ok(phase_request) => execute_quality_phase(&phase_request, phase_env, Some(shared)),
            Err(message) if request.common.output == OutputMode::Json => PhaseRun {
                code: pre_exec(
                    request.common.output,
                    phase_env.out,
                    phase_env.err,
                    message.message(),
                ),
                kind: PhaseKind::Selection,
                effects: PhaseEffects::default(),
            },
            Err(message) => {
                dx_output::write_stderr(phase_env.err, format_args!("dx: {message}\n"));
                PhaseRun {
                    code: 2,
                    kind: PhaseKind::Selection,
                    effects: PhaseEffects::default(),
                }
            }
        }
    }
}

fn wall_ms(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

fn phase_walls(
    output: OutputMode,
    actions: &ActionTally,
    shared: &mut UmbrellaChecks,
    (label, mut elapsed): (&str, Duration),
    err: &mut dyn Write,
) -> (Vec<PhaseWall>, bool) {
    let mut walls = Vec::new();
    let mut build_finished = true;
    if let Some(build) = shared.take_timing() {
        build_finished = build.finished;
        elapsed = elapsed.saturating_sub(build.wall);
        let counts = print_phase(
            output,
            actions,
            (SHARED_BUILD, build.wall),
            build.actions,
            err,
        );
        walls.push(
            PhaseWall::new(SHARED_BUILD.to_owned(), wall_ms(build.wall), counts).with_build(
                build.configured_targets,
                build.critical_path_ms,
                build.mnemonics,
            ),
        );
    }
    let counts = print_phase(output, actions, (label, elapsed), actions.take_phase(), err);
    walls.push(PhaseWall::new(label.to_owned(), wall_ms(elapsed), counts));
    (walls, build_finished)
}

fn run_step(
    base: &Base<'_>,
    memo: &MemoizedGraphQuery<'_>,
    run: &mut Run,
    current: (Command, &'static str),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Step {
    let (phase, label) = current;
    let output = base.request.common.output;
    let index = run.index;
    let phase_nonce = base
        .nonce
        .wrapping_add(u64::try_from(index).unwrap_or(u64::MAX));
    let Some((phase_reports, capture)) = capture_reports(base, phase, phase_nonce) else {
        return Step::Exit(pre_exec(
            output,
            out,
            err,
            "temporary report path is not UTF-8",
        )); // LCOV_EXCL_LINE - reason: defensive branch, issue: 1055
    };
    if let Some(path) = capture {
        run.collector.require_capture(index, path);
    }
    let locked_from = (base.fix_apply && phase != Command::Generate)
        .then(|| current_lock_inputs(base))
        .flatten();
    let started = Instant::now();
    let (
        PhaseRun {
            code,
            kind,
            effects,
        },
        forwarded,
    ) = if tests_in(base.request, phase).is_some() {
        relay_phase(
            base,
            run,
            (phase, label),
            phase_nonce,
            phase_reports,
            out,
            err,
        )
    } else {
        buffer_phase(
            base,
            run,
            (phase, label),
            phase_nonce,
            phase_reports,
            out,
            err,
        )
    };
    let (walls, build_finished) = phase_walls(
        output,
        base.actions,
        &mut run.shared,
        (label, started.elapsed()),
        err,
    );
    run.walls.extend(walls);
    run.proposed |= !base.fix_apply && effects.changes > 0;
    if effects.touched() {
        run.last_touched = Some(run.planned_through(index));
    }
    if base.fix_apply
        && (code != 0i32
            || effects
                .changes
                .saturating_add(effects.applied)
                .saturating_add(effects.not_applied)
                > 0)
    {
        memo.invalidate();
    }
    if base.fix_apply && effects.touched() {
        run.shared.sources_changed();
    }
    if phase == Command::Generate {
        run.generate_clean |= code == 0i32 && label == phase.name();
    } else {
        run.quality_applied |= effects.applied > 0;
        run.format_stale |= base.fix_apply
            && effects.applied > 0
            && matches!(phase, Command::Lint | Command::Typecheck);
    }
    run.collector.record_exit(index, code, kind);
    match forwarded {
        Ok(readable) => run.reports_ok &= readable,
        Err(exit) => {
            run.stdout_exit = Some(exit);
            run.skip_cause = String::from("output delivery failed");
            return Step::Stop;
        }
    }
    run.index = run.index.saturating_add(1);
    if code != 0i32
        && let Some(step) = run.on_failure(base.fix_apply, current, code, kind, build_finished)
    {
        return step;
    }
    if run.draining && !run.next_reads_stopped_build() {
        return Step::Stop;
    }
    if run.format_due() {
        run.plan_format();
    } else if run.rerun_due(base.fix_apply)
        && (run.index == run.phases.len()
            || (effects.applied > 0 && current_lock_inputs(base) != locked_from))
    {
        run.plan_generate();
    }
    Step::Next
}

fn current_lock_inputs(base: &Base<'_>) -> Option<BTreeMap<String, Vec<u8>>> {
    let sets = resolver_sets(base.tree)
        .inspect_err(|error| tracing::info!(%error, "cannot list the lock sets"))
        .ok()?;
    lock_inputs(base.workspace, &sets)
        .inspect_err(|error| tracing::info!(%error, "cannot read the lock inputs"))
        .ok()
}

fn stop_cause(label: &str, kind: PhaseKind, build_finished: bool) -> String {
    let stopped = if kind == PhaseKind::Cancelled && !build_finished {
        SHARED_BUILD
    } else {
        label
    };
    format!("{stopped} {}", kind.stop_reason())
}

fn settled_kind(code: i32, kind: PhaseKind) -> PhaseKind {
    if code != 0 && interrupted().is_some() {
        PhaseKind::Cancelled
    } else {
        kind
    }
}

fn buffer_phase(
    base: &Base<'_>,
    run: &mut Run,
    (phase, label): (Command, &'static str),
    phase_nonce: u64,
    phase_reports: Vec<ReportRequest>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> (PhaseRun, Result<bool, i32>) {
    let output = base.request.common.output;
    let mut phase_out = Vec::new();
    let mut phase_err = Vec::new();
    let mut ran = execute_phase(
        base,
        phase,
        phase_nonce,
        phase_reports,
        &mut phase_out,
        &mut phase_err,
        &mut run.shared,
    );
    ran.kind = settled_kind(ran.code, ran.kind);
    if ran.kind == PhaseKind::Selection && ran.code != 0i32 {
        explain_selection_stop(output, label, ran.code, (&mut phase_out, &mut phase_err));
    }
    let forwarded = forward_phase(
        out,
        err,
        output,
        (base.command, base.mode),
        label,
        (&phase_out, &phase_err),
        ran.code,
    );
    (ran, forwarded)
}

#[inline]
pub fn relay_command(
    (command, phase): (&str, &str),
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    run: &mut dyn FnMut(&mut dyn Write, &mut dyn Write) -> i32,
) -> Result<i32, i32> {
    if output != OutputMode::Json {
        return Ok(run(out, err));
    }
    let mut relay = Relay::new(out, output, (command, "default"), phase);
    let code = run(&mut relay, err);
    let readable = relay.finish(err, code, None)?;
    Ok(if code == 0i32 && !readable {
        operational_code()
    } else {
        code
    })
}

fn relay_phase(
    base: &Base<'_>,
    run: &mut Run,
    (phase, label): (Command, &'static str),
    phase_nonce: u64,
    phase_reports: Vec<ReportRequest>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> (PhaseRun, Result<bool, i32>) {
    let output = base.request.common.output;
    let mut relay = Relay::new(out, output, (base.command, base.mode), label);
    let mut tee = Tee::new(err);
    let mut ran = execute_phase(
        base,
        phase,
        phase_nonce,
        phase_reports,
        &mut relay,
        &mut tee,
        &mut run.shared,
    );
    ran.kind = settled_kind(ran.code, ran.kind);
    let phase_err = tee.into_copy();
    let stop =
        (ran.kind == PhaseKind::Selection && ran.code != 0i32).then_some(phase_err.as_slice());
    let forwarded = relay.finish(err, ran.code, stop);
    (ran, forwarded)
}

fn run_umbrella(
    request: &UmbrellaRequest,
    mut discarding: Option<&UmbrellaRequest>,
    env: Env<'_>,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        tree,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        actions,
        proc_root,
        edit_commit_json,
    } = env;
    let graph_memo = MemoizedGraphQuery::new(query_runner);
    let fix_apply = request.applies();
    let _files = (!fix_apply).then(FileSnapshot::begin);
    let fork_point = base_commit(workspace, &graph_memo);
    let writes_ignores =
        request.accept_reason.is_some() && request.common.output != OutputMode::Diff;
    let mut base = Base {
        actions,
        audit_today,
        ci,
        command: request.command.name(),
        edit_commit_json,
        fix_apply,
        fork_point: &fork_point,
        mode: if fix_apply || writes_ignores {
            "default"
        } else {
            "check"
        },
        nonce,
        pid,
        proc_root,
        query_runner: &graph_memo,
        request,
        runner,
        temp_dir,
        tree,
        workspace,
    };
    if let Some(exit) = preflight(&base, out, err) {
        return exit;
    }
    if let Some(reason) = &request.accept_reason {
        return accept_command::run_accept(&base, query_runner, reason, out, err);
    }
    let mut run = Run::new(request);
    while let Some(&current) = run.phases.get(run.index) {
        if current.0 != Command::Generate
            && let Some(later) = discarding.take()
            && (ci || !heap_keeps_analysis(query_runner, workspace, &request.bazel_startup_options))
        {
            base.request = later;
            run.shared.replan(later);
        }
        match run_step(&base, &graph_memo, &mut run, current, out, err) {
            Step::Next => {}
            Step::Stop => break,
            Step::Exit(exit) => return exit,
        }
    }
    let complete = write_phase_reports(&base, &mut run, out, err);
    finish_umbrella(&base, &graph_memo, &mut run, complete, out, err)
}

fn write_phase_reports(
    base: &Base<'_>,
    run: &mut Run,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> bool {
    let request = base.request;
    run.collector.skip_remaining(run.skip_cause.clone());
    run.collector.collect();
    let complete = run.collector.complete();
    let reasons = run.collector.reasons();
    let collection_failures: Vec<(&'static str, String)> = run
        .collector
        .collection_failures()
        .into_iter()
        .map(|(phase, reason)| (phase, format!("{phase} {reason}")))
        .collect();
    let messages: Vec<String> = collection_failures
        .iter()
        .map(|(_, message)| message.clone())
        .collect();
    report_problems(err, ErrorCode::CollectionFailed, &messages);
    run.reports_ok &= collection_failures.is_empty();
    if run.stdout_exit.is_none() {
        let announced = announce_outcome(
            out,
            request.common.output,
            base.command,
            &run.collector,
            &collection_failures,
        );
        if let Err(exit) = announced {
            run.stdout_exit = Some(exit);
        }
    }
    if run.stdout_exit.is_none() {
        let document = run.collector.document();
        for report in request
            .common
            .reports
            .iter()
            .filter(|report| report.format == StandardFormat::Sarif.name())
        {
            if let Err(error) = write_report_file(base.workspace, &report.destination, &document) {
                run.reports_ok = false;
                if let Err(exit) =
                    report_write_failed(out, err, request.common.output, &report.format, &error)
                {
                    run.stdout_exit = Some(exit);
                    break;
                }
                continue;
            }
            let announced = announce_report(
                out,
                err,
                request.common.output,
                &report.format,
                &report.destination,
                complete,
                &reasons,
            );
            if let Err(exit) = announced {
                run.stdout_exit = Some(exit);
                break;
            }
        }
    }
    run.collector.cleanup();
    if !matches!(request.common.output, OutputMode::Json)
        && (run.stop_code.is_some() || run.failed_code.is_some())
    {
        dx_output::write_stderr(
            err,
            format_args!("dx: phases: {}\n", run.collector.summary()),
        );
    }
    complete
}

fn finish_umbrella(
    base: &Base<'_>,
    memo: &MemoizedGraphQuery<'_>,
    run: &mut Run,
    complete: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let request = base.request;
    let mut verify_forward_exit: Option<i32> = None;
    let mut verification_failed = false;
    let verify_through = if base.fix_apply && run.stdout_exit.is_none() && run.stop_code.is_none() {
        run.last_touched
    } else {
        None
    };
    if let Some(through) = verify_through {
        memo.invalidate();
        let context = base.verify_context(base.nonce).following(run.phases.len());
        let verification = verify_fix(request, context, through, &run.failed_phases);
        run.reports_ok &= verification.buffered.readable;
        verification_failed = verification.failed_phase.is_some();
        if let Err(exit) =
            deliver_verification(out, err, request.common.output, base.command, &verification)
        {
            verify_forward_exit = Some(exit);
        }
    }
    let mut warned = request.command == Command::Check && run.shared.has_unplaced_files();
    let mut base_unavailable = false;
    let commits_base =
        if run.stdout_exit.is_none() && !base.fix_apply && request.command == Command::Check {
            match base.fork_point {
                Ok(commit) => Some(commit.as_str()),
                Err(error)
                    if matches!(error, BaseError::Git(_))
                        || (commits_enabled(base.workspace) && shallow_clone(base.workspace)) =>
                {
                    base_unavailable = true;
                    if let Err(exit) =
                        report_unavailable_base(&error.to_string(), request.common.output, out, err)
                    {
                        run.stdout_exit = Some(exit);
                    }
                    None
                }
                Err(_) => None,
            }
        } else {
            None
        };
    if let Some(commits) = commits_base {
        match lint_commits(
            commits,
            request.command,
            request.common.output,
            base.workspace,
            out,
            err,
        ) {
            Ok(Some(flagged)) => warned |= flagged,
            Ok(None) => base_unavailable = true,
            Err(exit) => run.stdout_exit = Some(exit),
        }
        if run.stdout_exit.is_none() {
            match flag_released_patches(base, commits, out, err) {
                Ok(Some(flagged)) => warned |= flagged,
                Ok(None) => base_unavailable = true,
                Err(exit) => run.stdout_exit = Some(exit),
            }
        }
    }
    let mut sets_mixed = false;
    if request.tests.is_some() && run.stdout_exit.is_none() && run.stop_code.is_none() {
        match flag_mixed_sets(base, out, err) {
            Ok(flagged) => sets_mixed = flagged,
            Err(exit) => run.stdout_exit = Some(exit),
        }
    }
    let code = match (run.stdout_exit, verify_forward_exit) {
        (Some(exit), _) | (None, Some(exit)) => exit,
        (None, None) => match run.stop_code.or(run.failed_code) {
            Some(phase_code) => phase_code,
            None if run.reports_ok
                && !verification_failed
                && !warned
                && !base_unavailable
                && !sets_mixed =>
            {
                0i32
            }
            None => 1i32,
        },
    };
    if request.common.output == OutputMode::Json
        && run.stdout_exit.is_none()
        && verify_forward_exit.is_none()
    {
        let finished = command_finished(
            code,
            &FinishedCounts {
                actions: base.actions.total(),
                bes_url: base.actions.bes_url(),
                phases: mem::take(&mut run.walls),
                results_complete: Some(complete),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return kept_child(err, code, exit);
        }
    }
    if code != 0i32
        && run.proposed
        && run.stdout_exit.is_none()
        && request.command == Command::Check
        && request.common.output != OutputMode::Json
        && let Ok(phase) = request.verify_quality_request(Command::Format)
    {
        dx_output::write_stderr(err, format_args!("{}\n", fix_hint(&phase)));
    }
    code
}

fn flag_mixed_sets(base: &Base<'_>, out: &mut dyn Write, err: &mut dyn Write) -> Result<bool, i32> {
    let mixed = load_sets(base.workspace)
        .map_err(LockFilesError::from)
        .and_then(|registry| {
            registry.map_or_else(
                || Ok(Vec::new()),
                |sets| {
                    mixed_sets(
                        base.workspace,
                        base.query_runner,
                        &base.request.bazel_startup_options,
                        &sets,
                    )
                },
            )
        });
    let messages: Vec<String> = match mixed {
        Ok(found) => found.iter().map(ToString::to_string).collect(),
        Err(error) => vec![format!("cannot check for mixed dependency sets: {error}")],
    };
    if base.request.common.output == OutputMode::Json {
        for message in &messages {
            let failure = Failure::new(ErrorCode::MixedDependencySets, message, 1i32);
            emit_event(out, &error_event_of(&failure)?)?;
        }
    } else {
        report_problems(err, ErrorCode::MixedDependencySets, &messages);
    }
    Ok(!messages.is_empty())
}

fn flag_released_patches(
    base: &Base<'_>,
    commits: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<bool>, i32> {
    let listed = run_git(
        base.workspace,
        &["ls-tree", "--name-only", commits, "--", "MODULE.bazel"],
    );
    let before = match listed {
        Ok(names) if names.is_empty() => return Ok(Some(false)),
        Ok(_) => run_git(
            base.workspace,
            &["show", &format!("{commits}:./MODULE.bazel")],
        ),
        Err(error) => Err(error),
    };
    let before = match before {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => {
            report_unavailable_base(&error.to_string(), base.request.common.output, out, err)?;
            return Ok(None);
        }
    };
    let flagged = match dx_exec_update::released_in_bumps(
        base.runner,
        &base.request.bazel_startup_options,
        base.workspace,
        base.temp_dir,
        &before,
    ) {
        Ok(flagged) => flagged,
        Err(error) => {
            dx_output::write_stderr(
                err,
                format_args!("dx: warning: patches: cannot check upstream fixes: {error}\n"),
            );
            return Ok(Some(false));
        }
    };
    for entry in &flagged {
        let (patch, version) = (&entry.0, &entry.1);
        let message = format!(
            "{}: the upstream fix is in {} {version}; delete the patch",
            patch.path, patch.module
        );
        if base.request.common.output == OutputMode::Json {
            let notice = NoticeEvent {
                related_command: Some(base.command.to_owned()),
                ..NoticeEvent::warning(NoticeCode::PatchUpstreamReleased, message)
            };
            emit_built(
                out,
                correlated(notice_event(&notice), base.command, "patches"),
            )?;
        } else {
            dx_output::write_stderr(err, format_args!("dx: warning: patches: {message}\n"));
        }
    }
    Ok(Some(!flagged.is_empty()))
}

fn lint_commits(
    base: &str,
    command: Command,
    output: OutputMode,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<bool>, i32> {
    if !commits_enabled(workspace) {
        return Ok(Some(false));
    }
    let range = format!("{base}..HEAD");
    let args = [LOG_ARGS.as_slice(), &[range.as_str()]].concat();
    let log = match run_git(workspace, &args) {
        Ok(log) => String::from_utf8_lossy(&log).into_owned(),
        Err(error) => {
            let message = format!("cannot read the commits in {range}: {error}");
            report_unavailable_base(&message, output, out, err)?;
            return Ok(None);
        }
    };
    let bad = conventional::lint(&log);
    let command_2 = command.name();
    for entry in &bad {
        let (hash, subject) = (&entry.0, &entry.1);
        let sha = hash.get(..12).unwrap_or(hash);
        let message = format!("{sha} {subject}: not a conventional commit");
        if output == OutputMode::Json {
            let notice = NoticeEvent {
                related_command: Some(command_2.to_owned()),
                ..NoticeEvent::warning(NoticeCode::CommitNotConventional, message)
            };
            emit_built(out, correlated(notice_event(&notice), command_2, "commits"))?;
        } else {
            dx_output::write_stderr(err, format_args!("dx: warning: commits: {message}\n"));
        }
    }
    Ok(Some(!bad.is_empty()))
}

fn commits_enabled(workspace: &Path) -> bool {
    dx_settings::load(workspace).is_ok_and(|settings| settings.conventional_commits)
}

fn report_unavailable_base(
    error: &str,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let message = format!("commits: {error}");
    if output == OutputMode::Json {
        let failure = Failure::new(ErrorCode::CommitsUnavailable, &message, operational_code());
        emit_event(out, &error_event_of(&failure)?)
    } else {
        report_problems(err, ErrorCode::CommitsUnavailable, &[message]);
        Ok(())
    }
}
