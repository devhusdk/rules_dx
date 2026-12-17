extern crate alloc;

mod breaking_base;
pub mod check_build;
mod clean_stamp;
mod generated_drift;
mod link_check;
mod quality_apply;
mod quality_emit;
mod quality_patch;
mod quality_reconcile;
mod quality_reports;
mod quality_security;
pub mod quality_set;
mod results;

#[cfg(test)]
#[path = "quality_skip_notes_tests.rs"]
mod quality_skip_notes_tests;
use crate::check_build::{ScopeMemo, SharedChecks, SharedRead};
use crate::clean_stamp::{CleanStamp, Recorded};
use crate::quality_apply::{apply_collected_changes, project_status, terminal_on_disk};
use crate::quality_emit::{EmitCounts, EmitInputs, emit_findings};
use crate::quality_patch::render_diff_patch;
use crate::quality_reports::{
    Snapshots, StandardReports, verified_snapshots, write_standard_reports,
};
use crate::results::{Collected, SkipNotes, collect_results, invert_repo_mapping};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use dx_adopt::build_output;
use dx_exec_core::bazel_hint::{recorded, refine};
use dx_exec_core::common::{
    BuildReadout, CODE_ANALYSIS_FAILED, CODE_BAZEL_FAILED, CODE_DIFF_FAILED,
    CODE_INVALID_ARGUMENTS, CODE_NOT_CONVERGED, CODE_UNREADABLE_BEP, Env, Failure, FileChange,
    LatchedOut, PhaseEffects, PhaseKind, PhaseRun, REASON_INCOMPLETE_COLLECTION, SourceRead,
    bazel_exit_event, bazel_failure_code, bep_error_code, check_stdout_write, emit_built,
    emit_event, findings_summary, operational_output, own_account, pre_exec, preset_rewritten,
    read_build_metrics, read_output_events, remove_scratch, report_dx_error, report_failure,
    resolve_failed, run_bazel_output, server_died, temp_path_not_utf8, warn_scope_excluded,
};
use dx_exec_core::guidance::{apply_hint, rerun_hint};
use dx_exec_core::notice_codes::{
    CODE_CHANGES_PROPOSED, CODE_CONFIG_READERS_UNCHECKED, CODE_TOOL_SKIPPED,
};
use dx_exec_reports::build_failures::{report_collected, report_unseen};
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_output::{
    ActionCounts, DiagnosticEvent, FindingCounts, FinishedCounts, NoticeEvent, OutputMode,
    Severity, command_finished, meets_threshold, notice_event, quality_started,
};
use dx_path::host::Os;
use dx_plan::args::{BREAKING_AGAINST_OPTION, Command, Invocation, QualityRequest};
use dx_plan::plan::{
    BuildPlan, Consumer, SKIP_OUTPUT_GROUP, Selection, bep_path, plan_build_with, rules_dx_label,
};
use dx_plan::reports::{Destination, PlannedReport, plan_reports};
use dx_plan::resolve::{
    MemoizedGraphQuery, QueryRunner, ResolveError, ResolvedScope, bound_config_files, path_filter,
    with_source_labels,
};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use std::rc::Rc;

pub type WriteAtomic = dyn Fn(&Path, &[u8]) -> io::Result<()>;

struct Settled {
    applied: BTreeMap<String, bool>,
    failed: bool,
    not_applied: Vec<(String, &'static str)>,
    sources: BTreeMap<String, SourceRead>,
    status: Vec<DiagnosticEvent>,
}

struct BepRead {
    events: Option<Rc<dx_bep::OutputEvents>>,
    foreign: dx_bep::Foreign,
    owned: bool,
    path: PathBuf,
}

impl BepRead {
    fn discard(&self) {
        if self.owned {
            remove_scratch(&self.path);
        }
    }
}

struct BuildFailure {
    build_stage: bool,
    code: i32,
    compile_only: bool,
    host: Option<String>,
}

impl BuildFailure {
    const fn severity(&self) -> u8 {
        if server_died(self.code) {
            3
        } else if self.compile_only {
            0
        } else if self.build_stage {
            1
        } else {
            2
        }
    }
}

struct BuildRun {
    actions: Option<ActionCounts>,
    failures: Vec<BuildFailure>,
}

struct Round<'round> {
    bep: &'round Path,
    bep_text: &'round str,
    consumer: Option<Consumer<'round>>,
    printed: RefCell<BTreeSet<String>>,
    resolved: &'round ResolvedScope,
    stdout_report: bool,
}

struct Slot<'slot> {
    announce: bool,
    host: Option<&'slot str>,
    shared: Option<&'slot mut SharedChecks>,
}

impl BuildRun {
    fn absorb(mut self, other: Self) -> Self {
        self.actions = add_actions(self.actions, other.actions);
        self.failures.extend(other.failures);
        self
    }

    fn code(&self) -> i32 {
        self.worst().map_or(0i32, |failure| failure.code)
    }

    fn compile_only(&self) -> bool {
        self.worst().is_some_and(|failure| failure.compile_only)
    }

    fn worst(&self) -> Option<&BuildFailure> {
        self.failures.iter().reduce(|worst, next| {
            if next.severity() > worst.severity() {
                next
            } else {
                worst
            }
        })
    }
}

fn add_actions(before: Option<ActionCounts>, now: Option<ActionCounts>) -> Option<ActionCounts> {
    match (before, now) {
        (Some(before), Some(now)) => Some(before + now),
        (before, now) => before.or(now),
    }
}

#[inline]
#[must_use]
pub fn execute_quality(invocation: &Invocation, env: Env<'_>) -> i32 {
    let request = match invocation.quality_request() {
        Ok(request) => request,
        Err(message) => {
            let Env { out, err, .. } = env;
            return pre_exec(invocation.output, out, err, message.message());
        }
    };
    execute_quality_request(&request, env)
}

#[inline]
pub fn execute_quality_request(request: &QualityRequest, env: Env<'_>) -> i32 {
    run_quality(
        request,
        env,
        &dx_atomic_fs::write_atomic,
        &mut PhaseKind::Selection,
        &mut PhaseEffects::default(),
        None,
    )
}

#[inline]
#[must_use]
pub fn execute_quality_phase(
    request: &QualityRequest,
    env: Env<'_>,
    shared: Option<&mut SharedChecks>,
) -> PhaseRun {
    execute_quality_phase_with_fs(request, env, &dx_atomic_fs::write_atomic, shared)
}

#[inline]
pub fn execute_quality_phase_with_fs(
    request: &QualityRequest,
    env: Env<'_>,
    fs: &WriteAtomic,
    shared: Option<&mut SharedChecks>,
) -> PhaseRun {
    let mut kind = PhaseKind::Selection;
    let mut effects = PhaseEffects::default();
    let code = run_quality(request, env, fs, &mut kind, &mut effects, shared);
    PhaseRun {
        code,
        kind,
        effects,
    }
}

fn run_quality(
    request: &QualityRequest,
    env: Env<'_>,
    fs: &WriteAtomic,
    kind: &mut PhaseKind,
    effects: &mut PhaseEffects,
    shared: Option<&mut SharedChecks>,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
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
    let graph_memo = MemoizedGraphQuery::new(query_runner);
    let code = run_quality_request(
        request,
        Env {
            workspace,
            runner,
            query_runner: &graph_memo,
            temp_dir,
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
        fs,
        kind,
        effects,
        shared,
    );
    latched.exit_code(code)
}

pub(crate) fn operational_build_output(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    lines: &[String],
) -> i32 {
    let message = format!("build output in change: {}", lines.join("; "));
    report_failure(
        output,
        out,
        err,
        &Failure::new("build_output_in_change", &message, 1),
    )
}

#[inline]
pub fn guard_build_output(
    workspace: &Path,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Option<i32> {
    match build_output::scan(workspace) {
        Err(error) => {
            let message = format!("build-output check failed: {error}");
            Some(report_failure(
                output,
                out,
                err,
                &Failure::new(
                    "build_output_git_failed",
                    &message,
                    dx_process::pre_exec_code(),
                )
                .without_usage(),
            ))
        }
        Ok(report) => {
            if !report.findings.is_empty() {
                let lines: Vec<String> = report
                    .findings
                    .iter()
                    .map(|finding| format!("{}: {}", finding.path, finding.reason))
                    .collect();
                return Some(operational_build_output(output, out, err, &lines));
            }
            if output != OutputMode::Json
                && let Some(note) = report.committed_skipped
            {
                dx_output::write_stderr(err, format_args!("dx: build-output check: {note}\n"));
            }
            None
        }
    }
}

pub(crate) fn read_skip_notes(
    events: &dx_bep::OutputEvents,
    foreign: &dx_bep::Foreign,
    workspace: &Path,
) -> SkipNotes {
    let Ok(account) = own_account(events, SKIP_OUTPUT_GROUP, workspace, foreign) else {
        return SkipNotes::new();
    };
    let mut notes = SkipNotes::new();
    for target in account.targets.iter().chain(&account.no_work) {
        for artifact in &target.artifacts {
            for line in String::from_utf8_lossy(&artifact.bytes).lines() {
                if !line.is_empty() {
                    let _added = notes
                        .entry(target.label.clone())
                        .or_default()
                        .insert(line.to_owned());
                }
            }
        }
    }
    notes
}

pub(crate) fn note_lines(notes: &SkipNotes) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut lines: Vec<String> = notes
        .values()
        .flatten()
        .filter(|line| seen.insert(line.split(':').next().unwrap_or(line)))
        .cloned()
        .collect();
    lines.sort();
    lines
}

pub(crate) fn skip_notice(command: &str, note: &str) -> NoticeEvent {
    NoticeEvent {
        related_command: Some(command.to_owned()),
        ..NoticeEvent::warning(CODE_TOOL_SKIPPED, note)
    }
}

fn resolve_owned(
    request: &QualityRequest,
    env: &Env<'_>,
    memo: &mut ScopeMemo,
) -> Result<Option<ResolvedScope>, ResolveError> {
    match memo.resolve(
        &request.targets,
        &request.bazel_startup_options,
        env.workspace,
        env.query_runner,
    ) {
        Ok(resolved) => Ok(Some(resolved)),
        Err(ResolveError::NoOwner { files, labels })
            if !files.is_empty() && files.len() == labels.len() =>
        {
            let kept: Vec<String> = request
                .targets
                .iter()
                .filter(|target| !files.contains(target))
                .cloned()
                .collect();
            if kept.is_empty() {
                return Ok(None);
            }
            memo.resolve(
                &kept,
                &request.bazel_startup_options,
                env.workspace,
                env.query_runner,
            )
            .map(Some)
        }
        Err(error) => Err(error),
    }
}

fn finish_unowned(request: &QualityRequest, env: &mut Env<'_>) -> i32 {
    match request.common.output {
        OutputMode::Json => {
            if let Err(exit) = emit_event(env.out, &command_finished(0, &FinishedCounts::default()))
            {
                return exit;
            }
        }
        OutputMode::Text { quiet: true } => {}
        OutputMode::Diff => dx_output::write_stderr(env.err, format_args!("no affected targets\n")),
        OutputMode::Text { quiet: false } => {
            if writeln!(env.out, "no affected targets").is_err() {
                return 1;
            }
        }
    }
    0
}

fn notify_bound_configs(
    request: &QualityRequest,
    env: &mut Env<'_>,
    bound: &[String],
) -> Result<(), i32> {
    if bound.is_empty() {
        return Ok(());
    }
    let message = format!(
        "checked only the owners of {}; run `dx check` to re-check everything that reads it",
        bound.join(" ")
    );
    if request.common.output == (OutputMode::Text { quiet: true }) {
        return Ok(());
    }
    if request.common.output == OutputMode::Json {
        let notice = NoticeEvent {
            related_command: Some(request.command.name().to_owned()),
            scope: Some(bound.to_vec()),
            ..NoticeEvent::info(CODE_CONFIG_READERS_UNCHECKED, message)
        };
        return emit_built(env.out, notice_event(&notice));
    }
    dx_output::write_stderr(env.err, format_args!("next: {message}\n"));
    Ok(())
}

fn run_quality_request(
    request: &QualityRequest,
    mut env: Env<'_>,
    fs: &WriteAtomic,
    kind: &mut PhaseKind,
    effects: &mut PhaseEffects,
    mut shared: Option<&mut SharedChecks>,
) -> i32 {
    let planned_reports = match plan_quality_reports(request, &mut env) {
        Ok(planned) => planned,
        Err(exit) => return exit,
    };
    let stdout_report = planned_reports
        .iter()
        .any(|report| report.destination == Destination::Stdout);
    let bep = bep_path(env.temp_dir, env.pid, env.nonce);
    let Some(bep_text) = bep.to_str() else {
        return operational_output(
            request.common.output,
            env.out,
            env.err,
            CODE_UNREADABLE_BEP,
            &temp_path_not_utf8(Os::host()),
        );
    };
    let rewritten = match rewrite_breaking_base(request, &mut env) {
        Ok(rewritten) => rewritten,
        Err(exit) => return exit,
    };
    let raw = request;
    let request = rewritten.as_ref().unwrap_or(request);
    let bound = bound_config_files(
        &request.targets,
        env.workspace,
        env.query_runner,
        &request.bazel_startup_options,
    );
    let mut local = ScopeMemo::default();
    let memo = shared
        .as_deref_mut()
        .map_or(&mut local, SharedChecks::memo_mut);
    let looked_up = resolve_owned(request, &env, memo).and_then(|found| {
        let marks = found
            .as_ref()
            .map(|scope| {
                memo.marks(
                    &scope.targets,
                    &request.bazel_startup_options,
                    env.workspace,
                    env.query_runner,
                )
            })
            .transpose()?;
        Ok(found.zip(marks))
    });
    let scoped = match looked_up {
        Ok(scoped) => scoped,
        Err(error) => {
            return resolve_failed(request.common.output, env.out, env.err, &error);
        }
    };
    if !bound.is_empty() {
        let notified = shared.as_ref().is_some_and(|checks| checks.notified());
        if !notified && let Err(exit) = notify_bound_configs(request, &mut env, &bound) {
            return exit;
        }
        if let Some(checks) = shared.as_deref_mut() {
            checks.mark_notified();
        }
    }
    let Some((resolved, extensions)) = scoped else {
        return finish_unowned(request, &mut env);
    };
    let consumer = Some(Consumer {
        extensions: &extensions,
    });
    let round = Round {
        resolved: &resolved,
        consumer,
        printed: RefCell::new(BTreeSet::new()),
        bep: &bep,
        bep_text,
        stdout_report,
    };
    let clean = CleanStamp::lookup(raw, env.workspace);
    let replayed = match clean.as_ref().and_then(|stamp| stamp.recorded(&resolved)) {
        Some(recorded) => {
            if let Some(checks) = shared {
                checks.forget(raw.command);
            }
            replay_clean(request, &mut env, kind, &round, recorded)
        }
        None => {
            run_rounds(request, raw, &mut env, kind, &round, shared).inspect(|(collected, run)| {
                if let Some(stamp) = &clean
                    && run.failures.is_empty()
                {
                    stamp.record(collected);
                }
            })
        }
    };
    let (mut collected, build_run) = match replayed {
        Ok(done) => done,
        Err(exit) => return exit,
    };
    if let Err(exit) = report_bazel_failure(request, &mut env, &build_run) {
        return exit;
    }
    let bazel_code = build_run.code();
    let compile_only = build_run.compile_only();
    let action_counts = build_run.actions;
    collected.complete = collected.complete && bazel_code == 0i32;
    let apply = request.applies();
    let settled = settle_changes(request, &env, fs, &mut collected, effects);
    let (emit_counts, reports_ok) = match emit_results(
        request,
        &mut env,
        &collected,
        &settled,
        (&planned_reports, stdout_report),
    ) {
        Ok(emitted) => emitted,
        Err(exit) => return exit,
    };
    let Settled { status, failed, .. } = &settled;
    let (diagnostics, finding_counts) = tally_findings(status, emit_counts.findings_omitted);
    if matches!(request.common.output, OutputMode::Text { .. }) && collected.complete && !failed {
        dx_output::write_stderr(
            env.err,
            format_args!("{}\n", findings_summary(status, collected.targets.len())),
        );
    }
    if let Err(exit) = report_incomplete(request, &mut env, &collected, bazel_code) {
        return exit;
    }
    let exit_code = if collected.complete && !failed && reports_ok {
        0i32
    } else if bazel_code != 0i32 {
        bazel_code
    } else {
        1i32
    };
    if request.common.output == OutputMode::Json {
        let counts = FinishedCounts {
            results_complete: Some(collected.complete),
            run_id: None,
            diagnostics: Some(diagnostics),
            findings: Some(finding_counts),
            changes: Some([0, collected.changes.len() as u64]),
            effects: apply.then_some([emit_counts.applied_count, emit_counts.not_applied_count]),
            tests: None,
            actions: action_counts,
            ..FinishedCounts::default()
        };
        if let Err(exit) = emit_event(env.out, &command_finished(exit_code, &counts)) {
            return exit;
        }
    }
    *kind = quality_phase(&collected, bazel_code, compile_only, reports_ok, *failed);
    exit_code
}

fn platform_option(key: &str) -> String {
    format!(
        "--platforms={}",
        rules_dx_label(&format!("tools/platforms:{key}"))
    )
}

fn run_rounds(
    request: &QualityRequest,
    raw: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    round: &Round<'_>,
    shared: Option<&mut SharedChecks>,
) -> Result<(Collected, BuildRun), i32> {
    let Some((head, tail)) = request.platforms.split_first() else {
        let slot = Slot {
            shared,
            announce: true,
            host: None,
        };
        return run_round(request, raw, env, kind, round, slot);
    };
    dx_process_core::state_loss::expect_switch("--platforms");
    let hosted = |key: &String| {
        let mut hosted = request.clone();
        hosted.bazel_options.push(platform_option(key));
        hosted
    };
    let first = Slot {
        shared: None,
        announce: true,
        host: Some(head.as_str()),
    };
    let (mut collected, mut run) = run_round(&hosted(head), raw, env, kind, round, first)?;
    for key in tail {
        let slot = Slot {
            shared: None,
            announce: false,
            host: Some(key.as_str()),
        };
        let (next, next_run) = run_round(&hosted(key), raw, env, kind, round, slot)?;
        collected.absorb(next);
        run = run.absorb(next_run);
    }
    Ok((collected, run))
}

fn replay_clean(
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    round: &Round<'_>,
    recorded: Recorded,
) -> Result<(Collected, BuildRun), i32> {
    let build = plan_quality_build(
        request,
        env,
        kind,
        (round.resolved, round.consumer),
        round.bep_text,
    )?;
    announce_quality_start(
        request,
        env,
        round.resolved,
        &build.summary,
        round.stdout_report,
    )?;
    emit_skip_notes(request, env, &note_lines(&recorded.notes))?;
    let run = BuildRun {
        actions: None,
        failures: Vec::new(),
    };
    Ok((recorded.collected(), run))
}

fn emit_skip_notes(
    request: &QualityRequest,
    env: &mut Env<'_>,
    notes: &[String],
) -> Result<(), i32> {
    for note in notes {
        if request.common.output == OutputMode::Json {
            let notice = skip_notice(request.command.name(), note);
            emit_built(env.out, notice_event(&notice))?;
        } else {
            dx_output::write_stderr(env.err, format_args!("dx: note: {note}\n"));
        }
    }
    Ok(())
}

fn run_round(
    request: &QualityRequest,
    raw: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    round: &Round<'_>,
    slot: Slot<'_>,
) -> Result<(Collected, BuildRun), i32> {
    let build = plan_quality_build(
        request,
        env,
        kind,
        (round.resolved, round.consumer),
        round.bep_text,
    )?;
    let Slot {
        shared: mut shared_checks,
        announce,
        host,
    } = slot;
    if announce {
        announce_quality_start(
            request,
            env,
            round.resolved,
            &build.summary,
            round.stdout_report,
        )?;
    }
    let shared_read = match shared_checks.as_mut() {
        Some(checks) => checks.read(raw, request, round.resolved, env, kind)?,
        None => None,
    };
    let (build_run, events) = if let Some(read) = shared_read {
        (
            shared_build_run(request, env, &read, (host, &round.printed))?,
            BepRead {
                path: read.bep,
                foreign: read.foreign,
                owned: false,
                events: read.events,
            },
        )
    } else {
        let (run, foreign, events) = run_quality_build(
            request,
            env,
            kind,
            &build,
            (round.bep, host, &round.printed),
        )?;
        (
            run,
            BepRead {
                path: round.bep.to_path_buf(),
                foreign,
                owned: true,
                events,
            },
        )
    };
    let collected = collect_run(request, env, kind, &events);
    if let Some(checks) = shared_checks {
        checks.finish_read();
    }
    Ok((collected?, build_run))
}

fn run_quality_build(
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    build: &BuildPlan,
    (bep, host, printed): (&Path, Option<&str>, &RefCell<BTreeSet<String>>),
) -> Result<(BuildRun, dx_bep::Foreign, Option<Rc<dx_bep::OutputEvents>>), i32> {
    let (bazel_code, readout) = run_build(request, env, kind, &build.argv, bep)?;
    let foreign = dx_bep::Foreign::default();
    let failures = if bazel_code == 0i32 {
        Vec::new()
    } else {
        match report_unseen(
            bep,
            &foreign,
            request.common.output,
            (&mut *env.out, &mut *env.err),
            &mut printed.borrow_mut(),
        ) {
            Ok(reported) => vec![BuildFailure {
                build_stage: reported.build_stage,
                code: bazel_code,
                compile_only: reported.compile_only,
                host: host.map(str::to_owned),
            }],
            Err(exit) => {
                remove_scratch(bep);
                return Err(exit);
            }
        }
    };
    let run = BuildRun {
        actions: readout.counts,
        failures,
    };
    Ok((run, foreign, None))
}

pub(crate) fn quality_marks(
    targets: &[String],
    startup: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<BTreeSet<String>, ResolveError> {
    let scope = with_source_labels(targets, workspace, runner, startup)?;
    dx_adopt::consumer_quality_marks(workspace, &scope).map_err(|error| ResolveError::Config {
        message: error.to_string(),
    })
}

pub(crate) fn run_build(
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    argv: &[String],
    bep: &Path,
) -> Result<(i32, BuildReadout), i32> {
    let code = run_bazel_output(
        request.common.output,
        env.out,
        env.err,
        env.workspace,
        env.runner,
        argv,
        &[],
    );
    let checked = code.inspect_err(|_| {
        remove_scratch(bep);
        *kind = PhaseKind::Host;
    })?;
    quality_set::remember(env.workspace, argv);
    Ok((checked, read_build_metrics(bep, env.actions)))
}

fn shared_build_run(
    request: &QualityRequest,
    env: &mut Env<'_>,
    read: &SharedRead,
    (host, printed): (Option<&str>, &RefCell<BTreeSet<String>>),
) -> Result<BuildRun, i32> {
    let failures = if read.code == 0i32 {
        Vec::new()
    } else {
        let reported = match &read.failures {
            Some(failures) => report_collected(
                failures,
                &read.foreign,
                request.common.output,
                (&mut *env.out, &mut *env.err),
                &mut printed.borrow_mut(),
            ),
            None => report_unseen(
                &read.bep,
                &read.foreign,
                request.common.output,
                (&mut *env.out, &mut *env.err),
                &mut printed.borrow_mut(),
            ),
        }?;
        vec![BuildFailure {
            build_stage: reported.build_stage,
            code: read.code,
            compile_only: reported.compile_only,
            host: host.map(str::to_owned),
        }]
    };
    Ok(BuildRun {
        actions: read.actions.clone(),
        failures,
    })
}

fn plan_quality_reports(
    request: &QualityRequest,
    env: &mut Env<'_>,
) -> Result<Vec<PlannedReport>, i32> {
    let planned_reports = plan_reports(
        env.workspace,
        request.command,
        &request.common.reports,
        &request.common.output,
    )
    .map_err(|error| pre_exec(request.common.output, env.out, env.err, &error.to_string()))?;
    if request.command == Command::Lint
        && !request.applies()
        && let Some(exit) =
            guard_build_output(env.workspace, request.common.output, env.out, env.err)
    {
        return Err(exit);
    }
    Ok(planned_reports)
}

fn rewrite_breaking_base(
    request: &QualityRequest,
    env: &mut Env<'_>,
) -> Result<Option<QualityRequest>, i32> {
    if !request
        .bazel_options
        .iter()
        .any(|option| option.starts_with(BREAKING_AGAINST_OPTION))
    {
        return Ok(None);
    }
    let context = breaking_base::Context {
        workspace: env.workspace,
        runner: env.runner,
        query_runner: env.query_runner,
        startup: &request.bazel_startup_options,
        temp_dir: env.temp_dir,
    };
    match breaking_base::resolve_options(&request.bazel_options, &context) {
        Ok(bazel_options) => Ok(Some(QualityRequest {
            bazel_options,
            ..request.clone()
        })),
        Err(error) => Err(report_dx_error(
            request.common.output,
            env.out,
            env.err,
            CODE_INVALID_ARGUMENTS,
            &error,
        )),
    }
}

fn announce_quality_start(
    request: &QualityRequest,
    env: &mut Env<'_>,
    resolved: &ResolvedScope,
    summary: &str,
    stdout_report: bool,
) -> Result<(), i32> {
    let out = &mut *env.out;
    let err = &mut *env.err;
    let apply = request.applies();
    let mode = if apply { "default" } else { "check" };
    if request.common.output == OutputMode::Json {
        emit_built(
            out,
            quality_started(request.command.name(), mode, request.unsafe_fixes),
        )?;
    } else if request.chatty()
        && !stdout_report
        && let Err(exit) = check_stdout_write(writeln!(out, "{summary}"))
    {
        return Err(exit);
    }
    warn_scope_excluded(request.common.output, out, err, &resolved.kept)?;
    Ok(())
}

fn plan_quality_build(
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    (resolved, consumer): (&ResolvedScope, Option<Consumer<'_>>),
    bep_text: &str,
) -> Result<BuildPlan, i32> {
    let build = match plan_build_with(
        request.command,
        resolved,
        &request.bazel_options,
        bep_text,
        &request.bazel_startup_options,
        Selection {
            consumer,
            unsafe_fixes: request.unsafe_fixes,
            online: request.online,
        },
    )
    .map_err(|error| format!("{error}"))
    {
        Ok(build) => build,
        Err(message) => return Err(pre_exec(request.common.output, env.out, env.err, &message)),
    };
    *kind = PhaseKind::Tool;
    Ok(build)
}

fn collect_run(
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    events: &BepRead,
) -> Result<Collected, i32> {
    let (bep, foreign) = (events.path.as_path(), &events.foreign);
    let (workspace, query_runner, temp_dir, pid, nonce) = (
        env.workspace,
        env.query_runner,
        env.temp_dir,
        env.pid,
        env.nonce,
    );
    let repo_mapping = || {
        let mut argv = dx_process::settingless_argv(
            dx_process::SettinglessVerb::Mod,
            &request.bazel_startup_options,
        );
        argv.extend(["dump_repo_mapping", ""].map(str::to_owned));
        let result = query_runner.run_query(&argv, workspace).ok()?;
        (result.code == Some(0i32))
            .then(|| invert_repo_mapping(&result.stdout))
            .flatten()
    };
    let stream = match &events.events {
        Some(stream) => Ok(Rc::clone(stream)),
        None => read_output_events(bep).map(Rc::new),
    };
    let collected = stream.and_then(|stream| {
        collect_results(&stream, foreign, workspace, &repo_mapping).map(|done| (stream, done))
    });
    let (output_events, mut collected) = match collected {
        Ok(collected) => collected,
        Err(error) => {
            events.discard();
            *kind = PhaseKind::Incomplete;
            return Err(report_dx_error(
                request.common.output,
                env.out,
                env.err,
                bep_error_code(&error),
                &error,
            ));
        }
    };
    collected.skip_notes = read_skip_notes(&output_events, foreign, workspace);
    if let Err(exit) = emit_skip_notes(request, env, &note_lines(&collected.skip_notes)) {
        events.discard();
        return Err(exit);
    }
    let link_requests = if request.online {
        link_check::read_requests(&output_events, foreign, workspace)
    } else {
        Vec::new()
    };
    events.discard();
    if !link_requests.is_empty() {
        let bazel = QueryBazel {
            query_runner,
            workspace,
            startup: &request.bazel_startup_options,
        };
        match link_check::Roots::query(&bazel) {
            Ok(roots) => {
                let tag = format!("dx-link-{pid}-{nonce}");
                let outcome =
                    link_check::run(&link_requests, &roots, temp_dir, &tag, &|job, output| {
                        quality_runner_live::run_request(job, output, Some("link-check"))
                            .map_err(|error| error.to_string())
                    });
                for result in &outcome.results {
                    collected.absorb_host_result(result, "dx lint --online", workspace);
                }
                collected.problems.extend(outcome.problems);
            }
            Err(error) => collected.problems.push(format!(
                "link check could not locate Bazel's roots: {error}"
            )),
        }
    }
    Ok(collected)
}

fn report_bazel_failure(
    request: &QualityRequest,
    env: &mut Env<'_>,
    run: &BuildRun,
) -> Result<(), i32> {
    for failure in &run.failures {
        report_host_failure(request, env, failure)?;
    }
    Ok(())
}

fn report_host_failure(
    request: &QualityRequest,
    env: &mut Env<'_>,
    failure: &BuildFailure,
) -> Result<(), i32> {
    let (bazel_code, compile_only, build_stage) =
        (failure.code, failure.compile_only, failure.build_stage);
    let host = &failure.host;
    let out = &mut *env.out;
    let err = &mut *env.err;
    let crashed = server_died(bazel_code);
    let (code, failed, fix) = if crashed {
        (
            bazel_failure_code(bazel_code),
            "run",
            "run the command again, or raise the Bazel server heap if it ran out of memory",
        )
    } else if compile_only {
        (
            refine(CODE_BAZEL_FAILED),
            "build",
            "fix the compile errors above",
        )
    } else if build_stage {
        (
            refine(CODE_BAZEL_FAILED),
            "build",
            "fix the build errors above",
        )
    } else {
        (
            refine(CODE_ANALYSIS_FAILED),
            "analysis",
            "fix the Bazel error above",
        )
    };
    let on_host = host
        .as_deref()
        .map_or_else(String::new, |key| format!(" for {key}"));
    let detail = format!(
        "{} {failed} failed{on_host} with Bazel exit {bazel_code}; results are incomplete",
        request.command.name()
    );
    if request.common.output == OutputMode::Json {
        emit_built(out, bazel_exit_event(code, &detail, bazel_code, "execute"))?;
    } else {
        dx_output::write_stderr(err, format_args!("dx: {code}: {detail}\n"));
        match recorded().filter(|hint| hint.code == code) {
            Some(hint) => {
                dx_output::write_stderr(err, format_args!("{}\n", hint.next));
            }
            None => {
                dx_output::write_stderr(err, format_args!("{}\n", rerun_hint(request, fix)));
            }
        }
    }
    Ok(())
}

fn settle_changes(
    request: &QualityRequest,
    env: &Env<'_>,
    fs: &WriteAtomic,
    collected: &mut Collected,
    effects: &mut PhaseEffects,
) -> Settled {
    let (workspace, query_runner, audit_today) = (env.workspace, env.query_runner, env.audit_today);
    let apply = request.applies();
    if let Some(filter) = path_filter(&request.targets, workspace) {
        collected.keep_paths(&filter);
    }
    dx_output::sort_diagnostics(&mut collected.initial);
    dx_output::sort_diagnostics(&mut collected.terminal);
    collected
        .changes
        .sort_by(|first, second| first.path.as_bytes().cmp(second.path.as_bytes()));

    let applied_outcome = apply_collected_changes(
        fs,
        workspace,
        apply,
        collected.complete,
        request.writable.as_deref(),
        &collected.changes,
    );
    let sources = applied_outcome.sources;
    let mut applied = applied_outcome.applied;
    let mut not_applied = applied_outcome.not_applied;
    if apply {
        for conflict in &collected.conflicts {
            let _unused1 = applied.insert(conflict.path.clone(), false);
            not_applied.push((conflict.path.clone(), conflict.reason));
        }
    }
    *effects = PhaseEffects {
        changes: collected.changes.len() as u64,
        applied: applied.values().filter(|written| **written).count() as u64,
        not_applied: not_applied.len() as u64,
    };
    let on_disk = terminal_on_disk(
        &applied,
        &collected.original_digests,
        &collected.terminal_digests,
    );
    let (mut status, _) = project_status(
        apply,
        &collected.initial,
        &collected.terminal,
        &on_disk,
        request.fail_on,
        !collected.changes.is_empty(),
    );
    quality_security::drop_excepted_findings(workspace, audit_today, &mut status);
    if request.command == Command::Lint {
        status.extend(generated_drift::findings(
            workspace,
            query_runner,
            &preset_rewritten(),
        ));
    }
    let failed = (!apply && !collected.changes.is_empty())
        || !not_applied.is_empty()
        || !collected.conflicts.is_empty()
        || !collected.unstable.is_empty()
        || status
            .iter()
            .any(|diagnostic| meets_threshold(diagnostic.severity, request.fail_on));
    Settled {
        applied,
        failed,
        not_applied,
        sources,
        status,
    }
}

fn emit_results(
    request: &QualityRequest,
    env: &mut Env<'_>,
    collected: &Collected,
    settled: &Settled,
    reports: (&[PlannedReport], bool),
) -> Result<(EmitCounts, bool), i32> {
    let (planned_reports, stdout_report) = reports;
    let Settled {
        sources,
        applied,
        not_applied,
        status,
        ..
    } = settled;
    let workspace = env.workspace;
    let apply = request.applies();
    let out = &mut *env.out;
    let err = &mut *env.err;
    let mut patch = String::new();
    if request.common.output == OutputMode::Diff {
        let verified: Vec<FileChange> = collected
            .changes
            .iter()
            .filter(|change| {
                !apply || matches!(sources.get(&change.path), Some(SourceRead::Bytes(_)))
            })
            .cloned()
            .collect();
        match render_diff_patch(sources, &verified) {
            Ok(rendered) => patch = rendered,
            Err(error) => {
                return Err(operational_output(
                    request.common.output,
                    out,
                    err,
                    CODE_DIFF_FAILED,
                    &error.to_string(),
                ));
            }
        }
    }

    let snapshots: Snapshots = if matches!(
        request.common.output,
        OutputMode::Json | OutputMode::Text { .. }
    ) {
        verified_snapshots(workspace, collected, sources, status)
    } else {
        Snapshots::new()
    };
    let emit_counts = emit_findings(
        &EmitInputs {
            request,
            status,
            changes: &collected.changes,
            applied,
            not_applied,
            conflicts: &collected.conflicts,
            patch: &patch,
            stdout_report,
            snapshots: &snapshots,
            original_digests: &collected.original_digests,
            terminal_digests: &collected.terminal_digests,
        },
        out,
        err,
    )?;

    if !apply && !collected.changes.is_empty() {
        if matches!(request.common.output, OutputMode::Text { .. }) {
            dx_output::write_stderr(
                err,
                format_args!("{}\n", apply_hint(request, collected.changes.len())),
            );
        } else if request.common.output == OutputMode::Json {
            let notice = NoticeEvent {
                related_command: Some(request.command.name().to_owned()),
                ..NoticeEvent::info(
                    CODE_CHANGES_PROPOSED,
                    apply_hint(request, collected.changes.len()),
                )
            };
            emit_built(out, notice_event(&notice))?;
        }
    }
    if request.common.output != OutputMode::Json
        && not_applied
            .iter()
            .any(|(_, reason)| *reason != REASON_INCOMPLETE_COLLECTION)
    {
        let action = "resolve the Not applied files listed above";
        dx_output::write_stderr(err, format_args!("{}\n", rerun_hint(request, action)));
    }
    let reports_ok = write_standard_reports(
        &StandardReports {
            workspace,
            collected,
            sources,
            status,
            planned: planned_reports,
            output: &request.common.output,
            stdout_report,
        },
        out,
        err,
    )?;
    Ok((emit_counts, reports_ok))
}

fn tally_findings(status: &[DiagnosticEvent], omitted: u64) -> ([u64; 3], FindingCounts) {
    let mut counts = [0u64; 3];
    let mut finding_counts = FindingCounts {
        omitted,
        ..FindingCounts::default()
    };
    for diagnostic in status {
        *finding_counts
            .by_tool
            .entry(diagnostic.tool.clone())
            .or_insert(0) += 1;
        if let Some(rule) = &diagnostic.rule {
            *finding_counts.by_rule.entry(rule.clone()).or_insert(0) += 1;
        }
        match diagnostic.severity {
            Severity::Info => counts[0] += 1,
            Severity::Warning => counts[1] += 1,
            Severity::Error => counts[2] += 1,
        }
    }
    (counts, finding_counts)
}

fn report_incomplete(
    request: &QualityRequest,
    env: &mut Env<'_>,
    collected: &Collected,
    bazel_code: i32,
) -> Result<(), i32> {
    let out = &mut *env.out;
    let err = &mut *env.err;
    for item in &collected.unstable {
        let detail = item.describe();
        if request.common.output == OutputMode::Json {
            emit_built(
                out,
                dx_output::error_event(CODE_NOT_CONVERGED, &detail, None, None, None),
            )?;
        } else {
            dx_output::write_stderr(err, format_args!("dx: {CODE_NOT_CONVERGED}: {detail}\n"));
            dx_output::write_stderr(
                err,
                format_args!(
                    "{}\n",
                    rerun_hint(request, "fix the conflicting tool configuration")
                ),
            );
        }
    }
    if let Some(detail) = collected.problem_detail() {
        if request.common.output == OutputMode::Json {
            emit_built(
                out,
                dx_output::error_event("incomplete_results", &detail, None, None, None),
            )?;
        } else {
            dx_output::write_stderr(err, format_args!("dx: incomplete_results: {detail}\n"));
            if bazel_code == 0i32 {
                let action = "make sure every target reports results";
                dx_output::write_stderr(err, format_args!("{}\n", rerun_hint(request, action)));
            }
        }
    }
    Ok(())
}

fn quality_phase(
    collected: &Collected,
    bazel_code: i32,
    compile_only: bool,
    reports_ok: bool,
    failed: bool,
) -> PhaseKind {
    if !collected.complete {
        if server_died(bazel_code) {
            PhaseKind::Host
        } else if compile_only {
            PhaseKind::Compile
        } else if bazel_code != 0 {
            PhaseKind::Tool
        } else {
            PhaseKind::Incomplete
        }
    } else if !collected.unstable.is_empty() {
        PhaseKind::NonConvergence
    } else if !reports_ok {
        PhaseKind::Report
    } else if failed {
        PhaseKind::Findings
    } else {
        PhaseKind::Clean
    }
}
