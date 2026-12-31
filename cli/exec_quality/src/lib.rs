extern crate alloc;

pub mod accept;
pub mod check_build;
mod generated_drift;
mod link_check;
mod partial_fixes;
mod quality_apply;
mod quality_emit;
mod quality_patch;
mod quality_reconcile;
mod quality_reports;
mod quality_security;
mod results;

#[cfg(test)]
#[path = "quality_skip_notes_tests.rs"]
mod quality_skip_notes_tests;
use crate::check_build::{Capture, Notified, ScopeMemo, SharedChecks, SharedRead, UmbrellaChecks};
use crate::partial_fixes::{LeftOut, keep_what_builds};
use crate::quality_apply::{
    ApplyOutcome, apply_collected_changes, project_status, terminal_on_disk,
};
use crate::quality_emit::{EmitCounts, EmitInputs, emit_findings, not_applied_hint};
use crate::quality_patch::render_diff_patch;
use crate::quality_reports::{
    Snapshots, StandardReports, verified_snapshots, write_standard_reports,
};
use crate::results::{Checked, Collected, SkipNotes, collect_results};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use core::mem;
use dx_adopt::SourceTree;
use dx_adopt::build_output;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::bazel_hint::{recorded, refine};
use dx_exec_core::common::{
    BazelEnd, BuildReadout, Env, Failure, FileChange, LatchedOut, PhaseEffects, PhaseKind,
    PhaseRun, REASON_BREAKS_BUILD, REASON_INCOMPLETE_COLLECTION, SourceRead, bazel_exit_event,
    bazel_failure_code, bep_error_code, check_stdout_write, emit_built, emit_event, error_event_of,
    findings_summary, host_failed, operational_output, partial_account, pre_exec, preset_rewritten,
    read_build_events, read_output_events, remove_scratch, report_failure, resolve_failed,
    run_bazel_to_end, stopped_bazel, temp_path_not_utf8, warn_scope_excluded,
};
use dx_exec_core::failure::report_next;
use dx_exec_core::guidance::{apply_hint, rerun_hint};
use dx_exec_core::repo_mapping::RepoMapping;
use dx_exec_reports::build_failures::{report_collected, report_unseen};
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_exec_reports::skipped_targets::{gap_reason, skipped_notice};
use dx_output::{
    ActionCounts, DiagnosticEvent, FindingCounts, FinishedCounts, NoticeEvent, OutputMode,
    Severity, command_finished, meets_threshold, notice_event, quality_started,
};
use dx_path::host::Os;
use dx_plan::args::{Command, Invocation, QualityRequest};
use dx_plan::disk::BAZEL_LOCAL_ENVIRONMENT_EXIT;
use dx_plan::plan::{
    BuildPlan, SKIP_OUTPUT_GROUP, Selection, bep_path, plan_build_with, platform_option,
    results_group, rules_dx_label,
};
use dx_plan::reports::{Destination, PlannedReport, plan_reports};
use dx_plan::resolve::base::{BaseError, base_commit};
use dx_plan::resolve::{
    Checks, Inert, MemoizedGraphQuery, Placed, QueryRunner, ResolveError, ResolvedScope,
    ScopedSources, SelectedChecks, Unplaced, bound_config_files, exclude, exclude_inert,
    named_files, opt_out_tag, unchecked_files, unplaced_files,
};
use dx_platforms::HOST_PLATFORMS;
use dx_process::interrupted_code;
use dx_process::runner::StopHold;
use dx_process_core::interrupted;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use std::rc::Rc;

pub type WriteAtomic = dyn Fn(&Path, &[u8]) -> io::Result<()>;

struct Settled {
    applied: BTreeMap<String, bool>,
    failed: bool,
    causes: BTreeMap<String, String>,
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
    broken_files: BTreeSet<String>,
    build_stage: bool,
    code: i32,
    compile_only: bool,
    explained: bool,
    host: Option<String>,
    stopped: bool,
}

impl BuildFailure {
    const fn severity(&self) -> u8 {
        if host_failed(self.code) {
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
    checks: SelectedChecks,
    inert_free: ResolvedScope,
    printed: RefCell<BTreeSet<String>>,
    resolved: &'round ResolvedScope,
    stdout_report: bool,
}

struct Notices<'run> {
    committed_unchecked: Option<&'run str>,
    bound: &'run [String],
    checks: &'run SelectedChecks,
    notified: &'run mut Notified,
    unchecked: &'run [String],
    unplaced: &'run Unplaced,
}

struct Slot<'slot> {
    announce: Option<Notices<'slot>>,
    host: Option<&'slot str>,
    shared: Option<&'slot mut SharedChecks>,
}

impl Notices<'_> {
    fn emit(self, request: &QualityRequest, env: &mut Env<'_>) -> Result<(), i32> {
        report_committed_unchecked(
            self.committed_unchecked,
            request.command.name(),
            request.common.output,
            env.out,
            env.err,
        )?;
        if !self.bound.is_empty() && !self.notified.bound_configs {
            notify_bound_configs(request, env, self.bound)?;
            self.notified.bound_configs = true;
        }
        notify_left_out(request, env, self.checks, &mut self.notified.skipped)?;
        if !self.unchecked.is_empty() && !self.notified.unchecked {
            notify_unchecked_files(request, env, self.unchecked)?;
            self.notified.unchecked = true;
        }
        if !self.unplaced.files.is_empty() {
            notify_unplaced_files(request, env, self.unplaced)?;
        }
        if !self.unplaced.unsourced.is_empty() {
            notify_unsourced_files(request, env, &self.unplaced.unsourced)?;
        }
        self.notified.warn_unread(
            request.common.output,
            env.out,
            env.err,
            &self.unplaced.unread,
        )
    }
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

    fn explained(&self) -> bool {
        self.failures.iter().any(|failure| failure.explained) && !self.stopped()
    }

    fn stopped(&self) -> bool {
        self.failures.iter().any(|failure| failure.stopped)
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
    run_quality(
        &request,
        env,
        &dx_atomic_fs::write_user_file,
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
    umbrella: Option<&mut UmbrellaChecks>,
) -> PhaseRun {
    execute_quality_phase_with_fs(request, env, &dx_atomic_fs::write_user_file, umbrella)
}

#[inline]
pub fn execute_quality_phase_with_fs(
    request: &QualityRequest,
    env: Env<'_>,
    fs: &WriteAtomic,
    umbrella: Option<&mut UmbrellaChecks>,
) -> PhaseRun {
    let mut kind = PhaseKind::Selection;
    let mut effects = PhaseEffects::default();
    let code = run_quality(request, env, fs, &mut kind, &mut effects, umbrella);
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
    umbrella: Option<&mut UmbrellaChecks>,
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
    let graph_memo = MemoizedGraphQuery::new(query_runner);
    let code = run_quality_request(
        request,
        Env {
            workspace,
            runner,
            query_runner: &graph_memo,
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
        fs,
        kind,
        effects,
        umbrella,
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
        &Failure::new(ErrorCode::BuildOutputInChange, &message, 1),
    )
}

#[inline]
pub fn guard_build_output(
    tree: &SourceTree,
    base: Result<&str, &BaseError>,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Option<String>, i32> {
    let scanned = match base {
        Err(BaseError::Git(detail)) => Err(DxError::infra(detail.clone())),
        _ => build_output::scan(tree, base.ok()),
    };
    match scanned {
        Err(error) => {
            let message = format!("build-output check failed: {error}");
            Err(report_failure(
                output,
                out,
                err,
                &Failure::new(ErrorCode::BuildOutputGitFailed, &message, error.exit_code())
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
                return Err(operational_build_output(output, out, err, &lines));
            }
            Ok(report
                .committed_skipped
                .map(|note| format!("build-output check: {note}")))
        }
    }
}

#[inline]
pub fn report_committed_unchecked(
    note: Option<&str>,
    command: &str,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let Some(note) = note else {
        return Ok(());
    };
    if output == OutputMode::Json {
        let notice = NoticeEvent {
            related_command: Some(command.to_owned()),
            ..NoticeEvent::warning(NoticeCode::FilesUnchecked, note)
        };
        return emit_built(out, notice_event(&notice));
    }
    dx_output::write_stderr(err, format_args!("dx: {note}\n"));
    Ok(())
}

pub(crate) fn read_skip_notes(
    events: &dx_bep::OutputEvents,
    foreign: &dx_bep::Foreign,
    workspace: &Path,
) -> Result<SkipNotes, DxError> {
    group_lines(events, SKIP_OUTPUT_GROUP, foreign, workspace)
}

pub(crate) fn group_lines(
    events: &dx_bep::OutputEvents,
    group: &str,
    foreign: &dx_bep::Foreign,
    workspace: &Path,
) -> Result<BTreeMap<String, BTreeSet<String>>, DxError> {
    let account = partial_account(events, group, workspace, foreign)?;
    let mut notes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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
    Ok(notes)
}

fn unchecked_note(note: String, checked: &Checked) -> Option<String> {
    let Some(((tool, paths), reason)) = note
        .split_once(": ")
        .and_then(|(head, reason)| Some((head.split_once(" on ")?, reason)))
    else {
        return Some(note);
    };
    let left: Vec<&str> = paths
        .split(' ')
        .filter(|path| !checked.contains(&(tool.to_owned(), (*path).to_owned())))
        .collect();
    (!left.is_empty()).then(|| format!("{tool} on {}: {reason}", left.join(" ")))
}

pub(crate) fn unchecked_notes(mut notes: SkipNotes, checked: &Checked) -> SkipNotes {
    notes.retain(|_, lines| {
        *lines = mem::take(lines)
            .into_iter()
            .filter_map(|note| unchecked_note(note, checked))
            .collect();
        !lines.is_empty()
    });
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
        ..NoticeEvent::warning(NoticeCode::ToolSkipped, note)
    }
}

fn notify_bound_configs(
    request: &QualityRequest,
    env: &mut Env<'_>,
    bound: &[String],
) -> Result<(), i32> {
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
            ..NoticeEvent::info(NoticeCode::ConfigReadersUnchecked, message)
        };
        return emit_built(env.out, notice_event(&notice));
    }
    dx_output::write_next_step(env.err, &message);
    Ok(())
}

const LISTED_LABELS: usize = 10;

fn listed_labels(labels: &[String]) -> String {
    let shown: Vec<&str> = labels
        .iter()
        .take(LISTED_LABELS)
        .map(String::as_str)
        .collect();
    let text = shown.join(" ");
    match labels.len().saturating_sub(shown.len()) {
        0 => text,
        more => format!("{text} and {more} more (--output=json lists all)"),
    }
}

fn notify_left_out(
    request: &QualityRequest,
    env: &mut Env<'_>,
    checks: &SelectedChecks,
    notified: &mut BTreeSet<(String, String)>,
) -> Result<(), i32> {
    let opted_out = format!("tagged {}", opt_out_tag(request.command));
    let unsure = format!(
        "without a {} check, whose package has errors",
        request.command.name()
    );
    let unchecked = format!(
        "with source files that no selected {} check covers",
        request.command.name()
    );
    let without_checks = format!("without a {} check", request.command.name());
    let groups = [
        (
            "tagged manual",
            &checks.manual,
            "; name a target to check it",
        ),
        (opted_out.as_str(), &checks.opted_out, ""),
        (
            unsure.as_str(),
            &checks.unsure,
            "; fix the package to check them",
        ),
        (
            unchecked.as_str(),
            &checks.unchecked,
            "; check a library target that lists the files",
        ),
        (without_checks.as_str(), &checks.without_checks, ""),
    ];
    for group in groups {
        notify_unchecked_targets(request, env, group, notified)?;
    }
    Ok(())
}

fn notify_unchecked_targets(
    request: &QualityRequest,
    env: &mut Env<'_>,
    (which, owners, next): (&str, &BTreeSet<String>, &str),
    notified: &mut BTreeSet<(String, String)>,
) -> Result<(), i32> {
    let fresh: Vec<String> = owners
        .iter()
        .filter(|owner| notified.insert((which.to_owned(), (*owner).clone())))
        .cloned()
        .collect();
    if fresh.is_empty() || request.common.output == (OutputMode::Text { quiet: true }) {
        return Ok(());
    }
    let is_json = request.common.output == OutputMode::Json;
    let labels = if is_json {
        fresh.join(" ")
    } else {
        listed_labels(&fresh)
    };
    let message = format!("did not check targets {which}: {labels}{next}");
    if is_json {
        let notice = NoticeEvent {
            labels: Some(fresh),
            related_command: Some(request.command.name().to_owned()),
            ..NoticeEvent::info(NoticeCode::TargetsSkipped, message)
        };
        return emit_built(env.out, notice_event(&notice));
    }
    dx_output::write_stderr(env.err, format_args!("dx: note: {message}\n"));
    Ok(())
}

fn notify_incompatible(
    request: &QualityRequest,
    env: &mut Env<'_>,
    skipped: &[(Option<String>, dx_bep::EventGap)],
    notified: &mut BTreeSet<(String, String)>,
) -> Result<(), i32> {
    let mut hosts: BTreeMap<Option<&str>, Vec<dx_bep::EventGap>> = BTreeMap::new();
    for (host, gap) in skipped {
        let host = host.as_deref();
        let key = format!("incompatible with {}", host.unwrap_or_default());
        if notified.insert((key, gap.label.clone().unwrap_or_default())) {
            hosts.entry(host).or_default().push(gap.clone());
        }
    }
    for (host, gaps) in hosts {
        skipped_notice(request.common.output, host, env.out, env.err, &gaps)?;
    }
    Ok(())
}

fn incompatible_files(
    files: BTreeSet<String>,
    owners: &BTreeMap<String, BTreeSet<String>>,
    collected: &Collected,
    hosts: usize,
) -> Vec<(String, Vec<String>)> {
    let mut skipped: BTreeMap<&str, BTreeSet<Option<&str>>> = BTreeMap::new();
    for (host, gap) in &collected.unfit {
        if let Some(label) = &gap.label {
            let _new = skipped.entry(label).or_default().insert(host.as_deref());
        }
    }
    files
        .into_iter()
        .filter(|file| !collected.original_digests.contains_key(file))
        .filter_map(|file| {
            let labels = owners.get(&file)?;
            labels
                .iter()
                .all(|label| {
                    skipped
                        .get(label.as_str())
                        .is_some_and(|on| on.len() >= hosts.max(1))
                })
                .then(|| (file, labels.iter().cloned().collect()))
        })
        .collect()
}

fn notify_incompatible_files(
    request: &QualityRequest,
    env: &mut Env<'_>,
    files: Vec<(String, Vec<String>)>,
    skipped: &[(Option<String>, dx_bep::EventGap)],
    notified: &mut BTreeSet<(String, String)>,
) -> Result<(), i32> {
    for (file, labels) in files {
        if !notified.insert(("incompatible file".to_owned(), file.clone())) {
            continue;
        }
        let reasons: BTreeSet<String> = skipped
            .iter()
            .filter(|(_, gap)| {
                gap.label
                    .as_ref()
                    .is_some_and(|label| labels.contains(label))
            })
            .map(|(host, gap)| {
                gap_reason(gap, host.as_deref()).unwrap_or_else(|| {
                    format!(
                        "incompatible with {}",
                        host.as_deref().unwrap_or("this platform")
                    )
                })
            })
            .collect();
        let message = format!(
            "dx did not check {file}, because no target that lists it fits the platform: {}: {}",
            labels.join(" "),
            reasons.into_iter().collect::<Vec<_>>().join("; ")
        );
        if request.common.output == OutputMode::Json {
            let notice = NoticeEvent {
                labels: Some(labels),
                related_command: Some(request.command.name().to_owned()),
                scope: Some(vec![file]),
                ..NoticeEvent::warning(NoticeCode::FilesUnchecked, message)
            };
            emit_built(env.out, notice_event(&notice))?;
        } else {
            dx_output::write_stderr(
                env.err,
                format_args!("dx: {}: {message}\n", NoticeCode::FilesUnchecked.name()),
            );
        }
    }
    Ok(())
}

fn notify_unchecked_files(
    request: &QualityRequest,
    env: &mut Env<'_>,
    unchecked: &[String],
) -> Result<(), i32> {
    const NEXT: &str = "run `dx check //...` to include the targets of other packages";
    let message = format!(
        "no target selected for these files checks them, so dx reports nothing about them: {}",
        unchecked.join(" ")
    );
    if request.common.output == OutputMode::Json {
        let notice = NoticeEvent {
            related_command: Some(request.command.name().to_owned()),
            scope: Some(unchecked.to_vec()),
            ..NoticeEvent::warning(NoticeCode::FilesUnchecked, format!("{message}; {NEXT}"))
        };
        return emit_built(env.out, notice_event(&notice));
    }
    dx_output::write_stderr(
        env.err,
        format_args!("dx: {}: {message}\n", NoticeCode::FilesUnchecked.name()),
    );
    dx_output::write_next_step(env.err, NEXT);
    Ok(())
}

fn find_unplaced(
    request: &QualityRequest,
    env: &Env<'_>,
    resolved: &ResolvedScope,
    marked: &Marked,
    notified: &mut Notified,
) -> Result<Unplaced, ResolveError> {
    let Some(placed) = marked.placed.as_ref().filter(|_| !notified.unplaced) else {
        return Ok(Unplaced::default());
    };
    let unplaced = unplaced_files(
        env.tree,
        resolved,
        placed,
        env.query_runner,
        &request.bazel_startup_options,
    )?;
    notified.unplaced = true;
    notified.unplaced_fails = unplaced.is_failing
        && dx_adopt::root_loads_rules_dx(env.tree).map_err(|error| ResolveError::adopt(&error))?;
    Ok(unplaced)
}

fn notify_unplaced_files(
    request: &QualityRequest,
    env: &mut Env<'_>,
    unplaced: &Unplaced,
) -> Result<(), i32> {
    const PLACE: &str = "run `dx generate --apply`. If that adds the file to no target, list it in a rule of its language, or its folder under `ignore_directories` in REPO.bazel";
    const LOAD: &str = "fix the packages that Bazel cannot load, and run dx again";
    let (problem, next) = if unplaced.is_uncertain {
        (
            "a package does not load, so dx cannot tell whether a target checks",
            LOAD,
        )
    } else {
        ("no target checks", PLACE)
    };
    if request.common.output == OutputMode::Json {
        let message = format!("{problem} {}; {next}", unplaced.files.join(" "));
        let notice = NoticeEvent {
            scope: Some(unplaced.files.clone()),
            ..NoticeEvent::warning(NoticeCode::FilesUnchecked, message)
        };
        return emit_built(env.out, notice_event(&notice));
    }
    for file in &unplaced.files {
        dx_output::write_stderr(
            env.err,
            format_args!(
                "dx: {}: {problem} {file}\n",
                NoticeCode::FilesUnchecked.name()
            ),
        );
    }
    dx_output::write_next_step(env.err, next);
    Ok(())
}

fn notify_unsourced_files(
    request: &QualityRequest,
    env: &mut Env<'_>,
    unsourced: &BTreeMap<String, Vec<String>>,
) -> Result<(), i32> {
    const NAMED: usize = 3;
    const NEXT: &str = "run `dx generate --apply`. If that adds the file to no target, list it in a rule of its language. To leave it out, list it in a `filegroup` tagged `no-format`, `no-lint` and `no-typecheck`";
    for (target, files) in unsourced {
        let named: Vec<&str> = files.iter().take(NAMED).map(String::as_str).collect();
        let more = match files.len().saturating_sub(NAMED) {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        let message = format!(
            "{target} uses files that no target checks: {}{more}",
            named.join(" ")
        );
        if request.common.output == OutputMode::Json {
            let notice = NoticeEvent {
                labels: Some(vec![target.clone()]),
                related_command: Some(request.command.name().to_owned()),
                scope: Some(files.clone()),
                ..NoticeEvent::warning(NoticeCode::FilesUnchecked, format!("{message}; {NEXT}"))
            };
            emit_built(env.out, notice_event(&notice))?;
        } else {
            dx_output::write_stderr(
                env.err,
                format_args!("dx: {}: {message}\n", NoticeCode::FilesUnchecked.name()),
            );
        }
    }
    if request.common.output != OutputMode::Json {
        dx_output::write_next_step(env.err, NEXT);
    }
    Ok(())
}

fn run_quality_request(
    request: &QualityRequest,
    mut env: Env<'_>,
    fs: &WriteAtomic,
    kind: &mut PhaseKind,
    effects: &mut PhaseEffects,
    umbrella: Option<&mut UmbrellaChecks>,
) -> i32 {
    let mut alone = (Notified::default(), Capture::default());
    let (mut shared, notified, capture) =
        umbrella.map_or((None, &mut alone.0, &mut alone.1), |checks| {
            let (shared, notified, capture) = checks.split();
            (Some(shared), notified, capture)
        });
    let (planned_reports, committed_unchecked) = match plan_quality_reports(request, &mut env) {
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
            ErrorCode::UnreadableBep,
            &temp_path_not_utf8(Os::host()),
        );
    };
    let bound = bound_config_files(&request.targets, env.workspace);
    let mut local = ScopeMemo::default();
    let memo = shared
        .as_deref_mut()
        .map_or(&mut local, SharedChecks::memo_mut);
    let looked_up = memo
        .resolve(
            &request.targets,
            &request.bazel_startup_options,
            env.tree,
            env.query_runner,
        )
        .and_then(|resolved| {
            let marked = memo.marks(
                &resolved.targets,
                &request.bazel_startup_options,
                env.tree,
                env.query_runner,
            )?;
            let checks = marked.select_noted(&resolved, request, env.workspace)?;
            Ok((resolved, marked, checks))
        });
    let (resolved, marked, checks) = match looked_up {
        Ok(found) => found,
        Err(error) => {
            return resolve_failed(request.common.output, env.out, env.err, &error);
        }
    };
    let unchecked: Vec<String> = marked
        .owned_files
        .as_ref()
        .map(|owned| unchecked_files(&request.targets, env.workspace, owned))
        .unwrap_or_default()
        .into_iter()
        .filter(|file| !bound.contains(file))
        .collect();
    let unplaced = match find_unplaced(request, &env, &resolved, &marked, notified) {
        Ok(unplaced) => unplaced,
        Err(error) => {
            return resolve_failed(request.common.output, env.out, env.err, &error);
        }
    };
    let notices = Notices {
        bound: &bound,
        checks: &checks,
        committed_unchecked: committed_unchecked.as_deref(),
        notified: &mut *notified,
        unchecked: &unchecked,
        unplaced: &unplaced,
    };
    let round = Round {
        inert_free: exclude_inert(resolved.clone(), &marked.inert),
        resolved: &resolved,
        checks: checks.clone(),
        printed: RefCell::new(BTreeSet::new()),
        bep: &bep,
        bep_text,
        stdout_report,
    };
    let (mut collected, build_run) = match run_rounds(
        request,
        request,
        &mut env,
        kind,
        &round,
        (shared, Some(notices)),
    ) {
        Ok(done) => done,
        Err(exit) => return exit,
    };
    if let Err(exit) =
        notify_incompatible(request, &mut env, &collected.skipped, &mut notified.skipped)
    {
        return exit;
    }
    let files = incompatible_files(
        named_files(&request.targets, env.workspace),
        &marked.owners,
        &collected,
        request.hosts.len(),
    );
    if let Err(exit) = notify_incompatible_files(
        request,
        &mut env,
        files,
        &collected.unfit,
        &mut notified.skipped,
    ) {
        return exit;
    }
    let left_out = format!(
        "whose {} check a Bazel filter left out",
        request.command.name()
    );
    let filtered = (
        left_out.as_str(),
        &collected.filtered,
        "; change the filter, such as `--build_tag_filters`, to check them",
    );
    if let Err(exit) = notify_unchecked_targets(request, &mut env, filtered, &mut notified.skipped)
    {
        return exit;
    }
    if let Err(exit) = report_bazel_failure(request, &mut env, &build_run) {
        return exit;
    }
    let mut bazel_code = build_run.code();
    let compile_only = build_run.compile_only();
    let mut stopped = build_run.stopped();
    let explained = build_run.explained() && collected.only_follow_on();
    let action_counts = build_run.actions;
    collected.complete = collected.complete && bazel_code == 0i32;
    let apply = request.applies();
    collected
        .changes
        .sort_by(|first, second| first.path.as_bytes().cmp(second.path.as_bytes()));
    let mut outcome = apply_collected_changes(
        fs,
        env.workspace,
        apply,
        collected.complete,
        &collected.changes,
    );
    if outcome.wrote() {
        env.tree.forget();
        if request.command == Command::Lint {
            let _hold = StopHold::start();
            let (mut checked, rebuilt, broken) = check_fixes(
                request,
                &mut env,
                &round,
                (fs, &collected.changes),
                &mut outcome,
            );
            let mut partial = None;
            if checked == FixCheck::Broken {
                partial = keep_what_builds(
                    request,
                    &mut env,
                    &round,
                    fs,
                    &broken,
                    (&mut collected, &mut outcome),
                );
                if let Some(signo) = partial.as_ref().and_then(|left| left.stopped) {
                    checked = FixCheck::Stopped(signo);
                }
            }
            if let Some(rebuilt) = rebuilt {
                checked = apply_follow_on_fixes(
                    request,
                    &mut env,
                    &round,
                    fs,
                    (&mut collected, &mut outcome),
                    rebuilt,
                );
            }
            if checked != FixCheck::Passed
                && let Err(exit) =
                    report_put_back(request, &mut env, &outcome, partial.as_ref(), checked)
            {
                return exit;
            }
            if let FixCheck::Stopped(signo) = checked {
                stopped = true;
                collected.complete = false;
                bazel_code = interrupted_code(signo);
            }
        }
    }
    let settled = settle_changes(request, &env, outcome, &mut collected, effects);
    capture.record(&collected, &settled.status);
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
    if request.common.output == (OutputMode::Text { quiet: false }) && collected.complete && !failed
    {
        dx_output::write_stderr(
            env.err,
            format_args!("{}\n", findings_summary(status, collected.targets.len())),
        );
    }
    if let Err(exit) = report_incomplete(request, &mut env, &collected, (bazel_code, explained)) {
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
    *kind = if stopped {
        PhaseKind::Host
    } else {
        quality_phase(&collected, bazel_code, compile_only, reports_ok, *failed)
    };
    exit_code
}

fn host_option(key: &str) -> String {
    if HOST_PLATFORMS.contains(&key) {
        platform_option(&rules_dx_label(&format!("tools/platforms:{key}")))
    } else {
        platform_option(key)
    }
}

fn hosted(request: &QualityRequest, key: &str) -> QualityRequest {
    let mut hosted = request.clone();
    hosted.bazel_options.push(host_option(key));
    hosted
}

fn run_rounds(
    request: &QualityRequest,
    raw: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    round: &Round<'_>,
    (shared, notices): (Option<&mut SharedChecks>, Option<Notices<'_>>),
) -> Result<(Collected, BuildRun), i32> {
    let Some((head, tail)) = request.hosts.split_first() else {
        let slot = Slot {
            shared,
            announce: notices,
            host: None,
        };
        return run_round(request, raw, env, kind, round, slot);
    };
    dx_process_core::state_loss::expect_switch("--platforms");
    let first = Slot {
        shared: None,
        announce: notices,
        host: Some(head.as_str()),
    };
    let (mut collected, mut run) = run_round(&hosted(request, head), raw, env, kind, round, first)?;
    for key in tail {
        let slot = Slot {
            shared: None,
            announce: None,
            host: Some(key.as_str()),
        };
        let (next, next_run) = run_round(&hosted(request, key), raw, env, kind, round, slot)?;
        collected.absorb(next);
        run = run.absorb(next_run);
    }
    Ok((collected, run))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FixCheck {
    Broken,
    Passed,
    Stopped(i32),
}

fn check_fixes(
    request: &QualityRequest,
    env: &mut Env<'_>,
    round: &Round<'_>,
    (fs, changes): (&WriteAtomic, &[FileChange]),
    outcome: &mut ApplyOutcome,
) -> (FixCheck, Option<Collected>, BTreeSet<String>) {
    let mut named_broken = BTreeSet::new();
    let mut checked = FixCheck::Passed;
    let mut rebuilt = None;
    while outcome.wrote() {
        let broken = match still_builds(request, env, round, ShowFailure::Yes) {
            Ok(collected) => {
                rebuilt = (checked == FixCheck::Passed).then_some(collected);
                break;
            }
            Err(broken) => broken,
        };
        if let Some(signo) = interrupted() {
            let _all = outcome.put_back(fs, env.workspace, changes, REASON_INCOMPLETE_COLLECTION);
            env.tree.forget();
            return (FixCheck::Stopped(signo), None, named_broken);
        }
        checked = FixCheck::Broken;
        named_broken.extend(broken.iter().cloned());
        let named = outcome.put_back(
            fs,
            env.workspace,
            changes
                .iter()
                .filter(|change| broken.contains(&change.path)),
            REASON_BREAKS_BUILD,
        );
        env.tree.forget();
        if !named {
            let _all = outcome.put_back(fs, env.workspace, changes, REASON_BREAKS_BUILD);
            break;
        }
    }
    (checked, rebuilt, named_broken)
}

const FOLLOW_ON_ROUNDS: usize = 3;

fn apply_follow_on_fixes(
    request: &QualityRequest,
    env: &mut Env<'_>,
    round: &Round<'_>,
    fs: &WriteAtomic,
    (collected, outcome): (&mut Collected, &mut ApplyOutcome),
    mut rebuilt: Collected,
) -> FixCheck {
    for _ in 0..FOLLOW_ON_ROUNDS {
        rebuilt
            .changes
            .sort_by(|first, second| first.path.as_bytes().cmp(second.path.as_bytes()));
        let mut step =
            apply_collected_changes(fs, env.workspace, true, rebuilt.complete, &rebuilt.changes);
        if !step.wrote() {
            break;
        }
        env.tree.forget();
        let Ok(next) = still_builds(request, env, round, ShowFailure::Yes) else {
            let _all = step.put_back(fs, env.workspace, &rebuilt.changes, REASON_BREAKS_BUILD);
            env.tree.forget();
            let restored = step.kept.is_empty();
            outcome.kept.append(&mut step.kept);
            outcome.causes.append(&mut step.causes);
            return match interrupted() {
                Some(signo) => FixCheck::Stopped(signo),
                None if restored => FixCheck::Passed,
                None => FixCheck::Broken,
            };
        };
        outcome.absorb_step(&mut collected.changes, step, &rebuilt.changes);
        collected.terminal = rebuilt.terminal;
        collected.terminal_digests = rebuilt.terminal_digests;
        rebuilt = next;
    }
    FixCheck::Passed
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ShowFailure {
    No,
    Yes,
}

fn still_builds(
    request: &QualityRequest,
    env: &mut Env<'_>,
    round: &Round<'_>,
    show: ShowFailure,
) -> Result<Collected, BTreeSet<String>> {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut quiet = Env {
        actions: env.actions,
        audit_today: env.audit_today,
        ci: env.ci,
        edit_commit_json: env.edit_commit_json,
        err: &mut err,
        nonce: env.nonce,
        out: &mut out,
        pid: env.pid,
        proc_root: env.proc_root,
        query_runner: env.query_runner,
        runner: env.runner,
        temp_dir: env.temp_dir,
        tree: env.tree,
        workspace: env.workspace,
    };
    let offline = QualityRequest {
        online: false,
        ..request.clone()
    };
    let ran = run_rounds(
        &offline,
        &offline,
        &mut quiet,
        &mut PhaseKind::Selection,
        round,
        (None, None),
    );
    remove_scratch(round.bep);
    let builds = match ran {
        Ok((collected, run)) if run.code() == 0i32 => Ok(collected),
        Ok((_, run)) => Err(run
            .failures
            .into_iter()
            .flat_map(|failure| failure.broken_files)
            .collect()),
        Err(_) => Err(BTreeSet::new()),
    };
    if builds.is_err() && show == ShowFailure::Yes {
        let _shown = env
            .out
            .write_all(&out)
            .and_then(|()| env.err.write_all(&err));
    }
    builds
}

fn report_put_back(
    request: &QualityRequest,
    env: &mut Env<'_>,
    outcome: &ApplyOutcome,
    left_out: Option<&LeftOut>,
    checked: FixCheck,
) -> Result<(), i32> {
    let stopped = matches!(checked, FixCheck::Stopped(_));
    let (problem, retry) = if stopped {
        (
            "dx stopped before it could build with these lint fixes",
            "run `dx lint --apply` again",
        )
    } else {
        (
            "dx could not build with these lint fixes",
            "run `dx lint --apply <file>` for one file at a time to keep the fixes that build",
        )
    };
    let (message, next) = if !outcome.kept.is_empty() {
        (
            format!(
                "{problem}, and it could not put back {}",
                outcome
                    .kept
                    .iter()
                    .map(|path| quality_emit::with_cause(path, outcome.causes.get(path)))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            retry,
        )
    } else if let Some(left) = left_out.filter(|left| !left.files.is_empty() && !stopped) {
        let unfixed = outcome.broke_build();
        let also = if unfixed.is_empty() {
            String::new()
        } else {
            format!(", and it put back {}", unfixed.join(" "))
        };
        (
            format!(
                "dx could not build with every lint fix, so it left out those of {} in {}{also}",
                left.rules.iter().cloned().collect::<Vec<_>>().join(" "),
                left.files.iter().cloned().collect::<Vec<_>>().join(" ")
            ),
            "fix the findings that are left by hand",
        )
    } else if outcome.wrote() {
        (
            format!(
                "dx could not build with the lint fixes of these files, so it put them back: {}",
                outcome.broke_build().join(" ")
            ),
            "fix the findings in these files by hand",
        )
    } else {
        (format!("{problem}, so it put every file back"), retry)
    };
    let code = ErrorCode::VerificationFailed;
    if request.common.output == OutputMode::Json {
        return emit_built(
            env.out,
            dx_output::error_event(code, &message, None, None, None),
        );
    }
    dx_output::write_stderr(env.err, format_args!("dx: {}: {message}\n", code.name()));
    dx_output::write_next_step(env.err, next);
    Ok(())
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
    let announced = plan_quality_build(
        request,
        env,
        kind,
        (round.resolved, &round.checks),
        round.bep_text,
    )?;
    let Slot {
        shared: mut shared_checks,
        announce,
        host,
    } = slot;
    if let Some(notices) = announce {
        announce_quality_start(
            request,
            env,
            round.resolved,
            &announced.summary,
            round.stdout_report,
        )?;
        notices.emit(request, env)?;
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
        let build = plan_quality_build(
            request,
            env,
            kind,
            (&round.inert_free, &round.checks),
            round.bep_text,
        )?;
        let (run, foreign, events) = run_quality_build(
            request,
            env,
            kind,
            (&build, &round.checks),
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
    let collected = collect_run(request, env, kind, &events, &build_run);
    if let Some(checks) = shared_checks {
        checks.finish_read();
    }
    let mut collected = collected?;
    for (on, _) in collected.skipped.iter_mut().chain(&mut collected.unfit) {
        *on = host.map(str::to_owned);
    }
    Ok((collected, build_run))
}

fn run_quality_build(
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    (build, checks): (&BuildPlan, &SelectedChecks),
    (bep, host, printed): (&Path, Option<&str>, &RefCell<BTreeSet<String>>),
) -> Result<(BuildRun, dx_bep::Foreign, Option<Rc<dx_bep::OutputEvents>>), i32> {
    let LaunchedBuild {
        events,
        failures: found,
        ran,
        readout,
    } = launch_build(request, env, &build.argv, bep);
    let bazel_code = finished_build(ran, request, env, kind, bep)?;
    let foreign = dx_bep::Foreign {
        owners: checks.owners.clone(),
        ..dx_bep::Foreign::default()
    };
    let failures = if bazel_code == 0i32 {
        Vec::new()
    } else {
        let seen = &mut printed.borrow_mut();
        let output = request.common.output;
        let reported = match &found {
            Some(found) => report_collected(
                found,
                &foreign,
                output,
                (&mut *env.out, &mut *env.err),
                seen,
            ),
            None => report_unseen(bep, &foreign, output, (&mut *env.out, &mut *env.err), seen),
        };
        match reported {
            Ok(reported) => vec![BuildFailure {
                broken_files: reported.broken_files,
                build_stage: reported.build_stage,
                code: bazel_code,
                compile_only: reported.compile_only,
                explained: reported.count > 0,
                host: host.map(str::to_owned),
                stopped: false,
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
    Ok((run, foreign, events))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marked {
    checks: Checks,
    excludes: Vec<String>,
    pub(crate) inert: Inert,
    pub(crate) owned_files: Option<Vec<String>>,
    owners: BTreeMap<String, BTreeSet<String>>,
    placed: Option<Placed>,
}

impl Marked {
    pub(crate) fn select(
        &self,
        resolved: &ResolvedScope,
        command: Command,
    ) -> Result<SelectedChecks, ResolveError> {
        self.checks.select(resolved, &self.excludes, command)
    }

    fn select_noted(
        &self,
        resolved: &ResolvedScope,
        request: &QualityRequest,
        workspace: &Path,
    ) -> Result<SelectedChecks, ResolveError> {
        let files = named_files(&request.targets, workspace);
        self.checks.select_for_files(
            resolved,
            &self.excludes,
            request.command,
            (&request.targets, &files),
        )
    }
}

pub(crate) fn mark_scope(
    sources: &mut ScopedSources,
    targets: &[String],
    startup: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
) -> Result<Marked, ResolveError> {
    let mut widened = sources.widen(targets, tree.root(), runner, startup)?;
    widened.checks.keep_unchecked_sources(tree)?;
    Ok(Marked {
        checks: widened.checks,
        excludes: exclude::load(tree)?,
        inert: widened.inert,
        owned_files: widened.owned_files,
        owners: widened.owners,
        placed: widened.placed,
    })
}

pub(crate) struct LaunchedBuild {
    pub events: Option<Rc<dx_bep::OutputEvents>>,
    pub failures: Option<dx_bep::BuildFailures>,
    pub ran: Result<BazelEnd, i32>,
    pub readout: BuildReadout,
}

pub(crate) fn launch_build(
    request: &QualityRequest,
    env: &mut Env<'_>,
    argv: &[String],
    bep: &Path,
) -> LaunchedBuild {
    let ran = run_bazel_to_end(
        request.common.output,
        env.out,
        env.err,
        env.workspace,
        env.runner,
        argv,
        &[],
    );
    let (readout, read) = read_build_events(bep, env.actions);
    let (events, failures) = read.unzip();
    LaunchedBuild {
        events: events.map(Rc::new),
        failures,
        ran,
        readout,
    }
}

pub(crate) fn finished_build(
    ran: Result<BazelEnd, i32>,
    request: &QualityRequest,
    env: &mut Env<'_>,
    kind: &mut PhaseKind,
    bep: &Path,
) -> Result<i32, i32> {
    let exit = match ran {
        Ok(BazelEnd::Exited(code)) => return Ok(code),
        Ok(BazelEnd::Signalled) => {
            report_failure(request.common.output, env.out, env.err, &stopped_bazel())
        }
        Err(exit) => exit,
    };
    remove_scratch(bep);
    *kind = PhaseKind::Host;
    Err(exit)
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
            broken_files: BTreeSet::new(),
            build_stage: reported.build_stage,
            code: read.code,
            compile_only: reported.compile_only,
            explained: reported.count > 0 && !read.stopped,
            host: host.map(str::to_owned),
            stopped: read.stopped,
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
) -> Result<(Vec<PlannedReport>, Option<String>), i32> {
    let planned_reports = plan_reports(
        env.workspace,
        request.command,
        &request.common.reports,
        &request.common.output,
    )
    .map_err(|error| pre_exec(request.common.output, env.out, env.err, &error.to_string()))?;
    let committed_unchecked = if request.guards_build_output() {
        guard_build_output(
            env.tree,
            base_commit(env.workspace, env.query_runner).as_deref(),
            request.common.output,
            env.out,
            env.err,
        )?
    } else {
        None
    };
    Ok((planned_reports, committed_unchecked))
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
    (resolved, checks): (&ResolvedScope, &SelectedChecks),
    bep_text: &str,
) -> Result<BuildPlan, i32> {
    let build = match plan_build_with(
        request.command,
        resolved,
        &request.bazel_options,
        bep_text,
        &request.bazel_startup_options,
        Selection {
            checks: &checks.labels(),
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
    build_run: &BuildRun,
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
        RepoMapping::read(workspace, query_runner, &request.bazel_startup_options)
            .ok()
            .map(RepoMapping::inverted)
    };
    let stream = match &events.events {
        Some(stream) => Ok(Rc::clone(stream)),
        None => read_output_events(bep).map(Rc::new),
    };
    let group = results_group(request.unsafe_fixes);
    let collected = stream.and_then(|stream| {
        let mut done = collect_results(&stream, foreign, group, workspace, &repo_mapping)?;
        done.skip_notes =
            unchecked_notes(read_skip_notes(&stream, foreign, workspace)?, &done.checked);
        let link_requests = if request.online {
            link_check::read_requests(&stream, foreign, workspace)?
        } else {
            Vec::new()
        };
        Ok((done, link_requests))
    });
    let (mut collected, link_requests) = match collected {
        Ok(collected) => collected,
        Err(error) => {
            events.discard();
            *kind = PhaseKind::Incomplete;
            let mut exit = error.exit_code();
            if build_run.stopped() || host_failed(build_run.code()) {
                *kind = PhaseKind::Host;
                exit = build_run.code();
                report_bazel_failure(request, env, build_run)?;
            }
            return Err(report_failure(
                request.common.output,
                env.out,
                env.err,
                &Failure::new(bep_error_code(&error), error.message(), exit)
                    .with_location(error.location().cloned()),
            ));
        }
    };
    if let Err(exit) = emit_skip_notes(request, env, &note_lines(&collected.skip_notes)) {
        events.discard();
        return Err(exit);
    }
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
                        quality_live::run_request(job, output, Some("link-check"))
                            .map_err(|error| error.to_string())
                    });
                for result in &outcome.results {
                    collected.absorb_host_result(result, "dx lint --online", workspace);
                }
                for problem in outcome.problems {
                    collected.lose_result(problem);
                }
            }
            Err(error) => collected.lose_result(format!(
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
        if failure.stopped {
            report_stop(request, env)?;
        } else {
            report_host_failure(request, env, failure)?;
        }
    }
    Ok(())
}

fn report_stop(request: &QualityRequest, env: &mut Env<'_>) -> Result<(), i32> {
    let mut stop = stopped_bazel();
    stop.message = format!(
        "{}; {} results are incomplete",
        stop.message,
        request.command.name()
    );
    dx_output::write_stderr(
        env.err,
        format_args!("dx: {}: {}\n", stop.code.name(), stop.message),
    );
    report_next(env.err, stop.code);
    if request.common.output == OutputMode::Json {
        emit_event(env.out, &error_event_of(&stop)?)?;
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
    let crashed = host_failed(bazel_code);
    let (code, failed, fix) = if crashed {
        (
            bazel_failure_code(bazel_code),
            "run",
            if bazel_code == BAZEL_LOCAL_ENVIRONMENT_EXIT {
                "fix the problem on this machine that Bazel names above"
            } else {
                "run the command again, or raise the Bazel server heap if it ran out of memory"
            },
        )
    } else if compile_only {
        (
            refine(ErrorCode::BazelFailed),
            "build",
            "fix the compile errors above",
        )
    } else if build_stage {
        (
            refine(ErrorCode::BazelFailed),
            "build",
            "fix the build errors above",
        )
    } else {
        (
            refine(ErrorCode::AnalysisFailed),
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
        dx_output::write_stderr(err, format_args!("dx: {}: {detail}\n", code.name()));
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
    outcome: ApplyOutcome,
    collected: &mut Collected,
    effects: &mut PhaseEffects,
) -> Settled {
    let (workspace, query_runner, audit_today) = (env.workspace, env.query_runner, env.audit_today);
    let apply = request.applies();
    let ApplyOutcome {
        mut applied,
        causes,
        kept,
        mut not_applied,
        sources,
    } = outcome;
    dx_output::sort_diagnostics(&mut collected.initial);
    dx_output::sort_diagnostics(&mut collected.terminal);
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
            env.tree,
            query_runner,
            &preset_rewritten(),
        ));
    }
    let failed = (!apply && !collected.changes.is_empty())
        || !not_applied.is_empty()
        || !kept.is_empty()
        || !collected.conflicts.is_empty()
        || (apply && !collected.deferred.is_empty())
        || !collected.unstable.is_empty()
        || status
            .iter()
            .any(|diagnostic| meets_threshold(diagnostic.severity, request.fail_on));
    Settled {
        applied,
        failed,
        causes,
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
        causes,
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
                !apply
                    || matches!(sources.get(&change.path), Some(SourceRead::Bytes(_)))
                        && !not_applied.iter().any(|(path, reason)| {
                            *path == change.path && *reason == REASON_BREAKS_BUILD
                        })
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
                    ErrorCode::DiffFailed,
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
            causes,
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

    if apply && !collected.deferred.is_empty() {
        let note = format!(
            "two targets fix {} differently, so only one fix is applied; run `dx {} --apply` again for the rest",
            collected
                .deferred
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            request.command.name()
        );
        if matches!(request.common.output, OutputMode::Text { .. }) {
            dx_output::write_stderr(err, format_args!("{note}\n"));
        } else if request.common.output == OutputMode::Json {
            let notice = NoticeEvent {
                related_command: Some(request.command.name().to_owned()),
                ..NoticeEvent::warning(NoticeCode::FixDeferred, note)
            };
            emit_built(out, notice_event(&notice))?;
        }
    }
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
                    NoticeCode::ChangesProposed,
                    apply_hint(request, collected.changes.len()),
                )
            };
            emit_built(out, notice_event(&notice))?;
        }
    }
    if let Some(hint) = not_applied_hint(request, not_applied) {
        dx_output::write_stderr(err, format_args!("{hint}\n"));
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
    (bazel_code, explained): (i32, bool),
) -> Result<(), i32> {
    let out = &mut *env.out;
    let err = &mut *env.err;
    for item in &collected.unstable {
        let detail = item.describe();
        if request.common.output == OutputMode::Json {
            emit_built(
                out,
                dx_output::error_event(ErrorCode::NotConverged, &detail, None, None, None),
            )?;
        } else {
            dx_output::write_stderr(
                err,
                format_args!("dx: {}: {detail}\n", ErrorCode::NotConverged.name()),
            );
            dx_output::write_stderr(
                err,
                format_args!(
                    "{}\n",
                    rerun_hint(request, "fix the conflicting tool configuration")
                ),
            );
        }
    }
    if let Some(detail) = collected.problem_detail().filter(|_| !explained) {
        if request.common.output == OutputMode::Json {
            emit_built(
                out,
                dx_output::error_event(ErrorCode::IncompleteResults, &detail, None, None, None),
            )?;
        } else {
            dx_output::write_stderr(
                err,
                format_args!("dx: {}: {detail}\n", ErrorCode::IncompleteResults.name()),
            );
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
        if host_failed(bazel_code) {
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
