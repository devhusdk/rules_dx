use super::{
    RootOutcome, RunMode, SetDetail, record_backend_error, record_named, runner_status,
    unavailable_message,
};
use crate::chosen::Chosen;
use crate::guard::{self, ApplyGuard};
use crate::npm_peers::PeerWatch;
use crate::staged::{Differing, StagedError, ToolRun, run_staged_core, write_outputs};
use crate::step;
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets::{self, Ecosystem, ResolvedSet, ResolvedTarget, Selection};
use dx_error::code::ErrorCode;
use dx_error::{DxError, ErrorKind, Location};
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, network_env, offline_summary, windows_env,
};
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_exec_reports::uv_tools::UvTools;
use dx_plan::args::Invocation;
use dx_process::root_lock;
use dx_process_core::shell;
use dx_update::backend;
use dx_update::backend::BackendError;
use dx_update::backend::BackendPlan;
use dx_update::backend::CheckPlan;
use dx_update::backend::Run;
use dx_update::backend::StagedRun;
use dx_update::backend::UvClosure;
use dx_update::outcome::ReportedStatus;
use dx_update::outcome::SetOutcome;
use dx_update::outcome::SetStatus;
use dx_update::recovery;
use dx_update::recovery::RetryMode;
use std::env;
use std::io;
use std::io::Write;
use std::path::Path;

#[derive(Default)]
struct Outcomes {
    attempted: Vec<SetOutcome>,
    details: BTreeMap<String, SetDetail>,
}

struct Refused {
    infra: bool,
    message: String,
    status: SetStatus,
}

pub(super) fn execute_configured(
    invocation: &Invocation,
    env: Env<'_>,
    chosen: &Chosen,
    guard: Option<&ApplyGuard>,
    verbose: bool,
) -> i32 {
    let mode = RunMode::of(invocation);
    let Env {
        workspace,
        runner,
        query_runner,
        out,
        err,
        ..
    } = env;
    let resolved = &chosen.targets;
    if invocation.output == dx_output::OutputMode::Json {
        if let Err(exit) = emit_built(
            out,
            dx_output::command_started(invocation.command.name(), mode.mode_text()),
        ) {
            return abandon(err, guard, workspace, exit);
        }
    } else if verbose && !resolved.is_empty() {
        let summary = offline_summary(display_summary(resolved, mode), invocation.offline);
        for line in core::iter::once(&summary).chain(&chosen.lock_lines) {
            if let Err(exit) = check_stdout_write(writeln!(out, "{line}")) {
                return abandon(err, guard, workspace, exit);
            }
        }
    }
    if let Err(exit) = chosen.emit_gaps(invocation.output, out) {
        return abandon(err, guard, workspace, exit);
    }
    let mut outcomes = Outcomes::default();
    let bazel = QueryBazel {
        query_runner,
        workspace,
        startup: &invocation.bazel_startup_options,
    };
    let mut tools = UvTools::new(runner, &bazel, workspace, invocation.offline);
    for target in resolved {
        run_configured_target(
            &mut outcomes,
            target,
            runner,
            &mut tools,
            workspace,
            invocation,
        );
        if let Some(apply) = guard {
            roll_back_failed(&mut outcomes, apply, workspace, &target.set.name);
        }
    }
    if let Some(message) = missing_root_lock(&outcomes, guard.is_some(), workspace, invocation)
        && let Err(exit) = Chosen::unchecked(message).emit_gaps(invocation.output, out)
    {
        return exit;
    }
    let root = match guard {
        Some(apply) => settle_root_lock(&outcomes, apply, runner, workspace, invocation, err),
        None => check_root_lock(runner, workspace, invocation),
    };
    let selected: Vec<String> = resolved
        .iter()
        .map(|target| target.set.name.clone())
        .collect();
    let changed: BTreeMap<String, Vec<String>> = guard.map_or_else(BTreeMap::new, |apply| {
        selected
            .iter()
            .map(|name| (name.clone(), apply.changed_in(workspace, name)))
            .collect()
    });
    if guard.is_some() && mode == RunMode::Update {
        settle_unchanged(&mut outcomes, resolved, &changed);
    }
    let packages: BTreeMap<String, Vec<String>> = resolved
        .iter()
        .filter_map(|target| match target.request {
            Selection::Full => None,
            Selection::Packages(ref names) => Some((target.set.name.clone(), names.clone())),
        })
        .collect();
    super::finish_update(super::FinishUpdate {
        invocation,
        out,
        err,
        selected,
        attempted: outcomes.attempted,
        details: outcomes.details,
        verbose,
        mode,
        changed,
        packages,
        root,
    })
}

impl Outcomes {
    fn failed(&self, name: &str) -> bool {
        self.attempted.iter().any(|outcome| {
            outcome.set == name
                && matches!(outcome.status, SetStatus::Failed | SetStatus::Unsupported)
        })
    }

    fn note(&mut self, name: &str, text: &str) {
        if let Some(detail) = self.details.get_mut(name) {
            detail.message.push_str("; ");
            detail.message.push_str(text);
        }
    }
}

fn abandon(err: &mut dyn Write, guard: Option<&ApplyGuard>, workspace: &Path, code: i32) -> i32 {
    if let Some(apply) = guard {
        super::report_restored(err, &apply.restore_all(workspace));
    }
    code
}

fn roll_back_failed(outcomes: &mut Outcomes, guard: &ApplyGuard, workspace: &Path, name: &str) {
    if !outcomes.failed(name) {
        return;
    }
    if let Some(summary) = guard.restore_set(workspace, name).summary() {
        outcomes.note(name, &summary);
    }
}

fn any_updated(outcomes: &Outcomes) -> bool {
    outcomes
        .attempted
        .iter()
        .any(|outcome| outcome.status == SetStatus::Updated)
}

fn missing_root_lock(
    outcomes: &Outcomes,
    applies: bool,
    workspace: &Path,
    invocation: &Invocation,
) -> Option<String> {
    let due = invocation.targets.is_empty() || (applies && any_updated(outcomes));
    let absent = matches!(workspace.join(root_lock::ROOT_LOCK).try_exists(), Ok(false));
    if invocation.offline || !(due && absent) {
        return None;
    }
    let verb = if applies { "updated" } else { "checked" };
    Some(format!(
        "not {verb}: {} does not exist; `{}` creates it",
        root_lock::ROOT_LOCK,
        shell::join(&root_lock::argv(&lock_refresh_head(invocation)))
    ))
}

fn settle_root_lock(
    outcomes: &Outcomes,
    guard: &ApplyGuard,
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    invocation: &Invocation,
    err: &mut dyn Write,
) -> Option<RootOutcome> {
    let applied = any_updated(outcomes);
    if !applied {
        super::report_restored(err, &guard.restore_root(workspace));
    }
    let whole = invocation.targets.is_empty();
    if invocation.offline || !(applied || whole) {
        return None;
    }
    let head = lock_refresh_head(invocation);
    let error = match root_lock::refresh(runner, workspace, &head) {
        Ok(root_lock::RootLock::Rewritten) if whole => {
            return Some(settled(
                ReportedStatus::Updated,
                format!("updated {}", root_lock::ROOT_LOCK),
            ));
        }
        Ok(root_lock::RootLock::Unchanged) if whole => return Some(root_current()),
        Ok(_) => return None,
        Err(error) => error,
    };
    let restored = guard
        .restore_root(workspace)
        .summary()
        .map_or_else(String::new, |summary| format!("; {summary}"));
    let kept = if applied {
        "; the updated sets keep their changes"
    } else {
        ""
    };
    let message = format!(
        "{} not refreshed: {error}{restored}{kept}; fix the error, then run `{}`",
        root_lock::ROOT_LOCK,
        shell::join(&root_lock::argv(&head))
    );
    Some(root_failed(&error, message, None))
}

fn check_root_lock(
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    invocation: &Invocation,
) -> Option<RootOutcome> {
    if invocation.offline || !invocation.targets.is_empty() {
        return None;
    }
    let head = lock_refresh_head(invocation);
    match root_lock::check(runner, workspace, &head) {
        Ok(root_lock::Freshness::Stale { code }) => {
            let message = format!(
                "{} is stale: bazel mod deps --lockfile_mode=error exited {code}; run `dx update --apply`",
                root_lock::ROOT_LOCK
            );
            let mut stale = settled(ReportedStatus::Failed, message);
            stale.detail.failure_code = Some(ErrorCode::LockStale);
            Some(stale)
        }
        Ok(root_lock::Freshness::Current) => Some(root_current()),
        Ok(_) => None,
        Err(error) => {
            let message = format!("{} not checked: {error}", root_lock::ROOT_LOCK);
            Some(root_failed(&error, message, Some(ErrorCode::LockFailed)))
        }
    }
}

fn settled(status: ReportedStatus, message: String) -> RootOutcome {
    RootOutcome {
        status,
        detail: SetDetail {
            message,
            failure_code: None,
            infra: false,
            location: None,
        },
    }
}

fn root_current() -> RootOutcome {
    settled(
        ReportedStatus::Current,
        format!("{} is current", root_lock::ROOT_LOCK),
    )
}

fn root_failed(
    error: &root_lock::RefreshError,
    message: String,
    code: Option<ErrorCode>,
) -> RootOutcome {
    let mut failed = settled(ReportedStatus::Failed, message);
    let unread = matches!(*error, root_lock::RefreshError::Read { .. });
    failed.detail.failure_code = code;
    failed.detail.infra = error.kind() == ErrorKind::Infra;
    failed.detail.location = unread.then(|| Location::new(root_lock::ROOT_LOCK));
    failed
}

fn lock_refresh_head(invocation: &Invocation) -> dx_process::BazelHead {
    dx_process::BazelHead::default().with_startup(invocation.bazel_startup_options.clone())
}

fn run_configured_target(
    outcomes: &mut Outcomes,
    target: &ResolvedTarget,
    runner: &dyn dx_process::Runner,
    tools: &mut UvTools<'_>,
    workspace: &Path,
    invocation: &Invocation,
) {
    let Outcomes {
        ref mut attempted,
        ref mut details,
    } = *outcomes;
    let mode = RunMode::of(invocation);
    let set = &target.set;
    let verb = mode.verb();
    if let Some(refused) = precheck(workspace, set, mode) {
        record_named(
            attempted,
            details,
            &set.name,
            refused.status,
            refused.message,
        );
        mark(details, set, refused.infra, None);
        return;
    }
    if let Some(error) = backend::host_env_refusal(set, mode == RunMode::Check, &|key| {
        env::var_os(key).is_some()
    }) {
        record_backend_error(attempted, details, &error, verb, &set.name);
        return;
    }
    let rejected = mode == RunMode::Update && invocation.offline;
    let closure = closure_for(set, tools, rejected);
    let planned = plan_target(workspace, target, invocation, mode, &closure);
    let runs = match planned {
        Err(error) => {
            record_backend_error(attempted, details, &error, verb, &set.name);
            return;
        }
        Ok(CheckPlan::Pinned) => {
            record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Pinned,
                pinned_line(set),
            );
            return;
        }
        Ok(CheckPlan::Unavailable) => {
            record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Unsupported,
                unavailable_message(&set.name),
            );
            return;
        }
        Ok(CheckPlan::Staged(run)) => {
            return run_staged(outcomes, target, &run, runner, workspace, mode);
        }
        Ok(CheckPlan::Run { argv, env }) => {
            vec![Run { argv, env }]
        }
        Ok(CheckPlan::Sequence(runs)) => runs,
    };
    let bazel = runs.iter().any(|run| backend::runs_bazel(&run.argv));
    let guarded = (mode == RunMode::Check && bazel).then(|| guard::guard_set(workspace, set));
    let peers = (mode == RunMode::Update).then(|| PeerWatch::take(workspace, set));
    let failure = launch_all(runner, workspace, &runs).or_else(|| {
        let watch = peers?;
        let head = invocation.bazel_head();
        watch
            .settle(workspace, &head, set, &mut |run| {
                launch_all(runner, workspace, core::slice::from_ref(run))
                    .map_or(Ok(()), |failed| Err(DxError::new(failed.kind, failed.text)))
            })
            .err()
            .map(|error| step::Failure {
                exited: false,
                kind: error.kind(),
                text: error.message().to_owned(),
            })
    });
    let check_exited_nonzero =
        mode == RunMode::Check && failure.as_ref().is_some_and(|failed| failed.exited);
    let ok = match mode {
        RunMode::Update => (SetStatus::Updated, success_line(set, &target.request)),
        RunMode::Check => (SetStatus::Current, current_line(set)),
    };
    let (status, mut message) = runner_status(failure.as_ref(), verb, &set.name, ok);
    if let Some(wrote) = guarded.and_then(|files| files.restore(workspace).summary()) {
        record_check_wrote(attempted, details, set, verb, &wrote);
        return;
    }
    if check_exited_nonzero {
        message.push_str(&check_failed_hint(set, invocation.offline));
    }
    if failure.as_ref().is_some_and(|failed| failed.exited)
        && let Some(advice) = dependency_sets::python_advice(workspace, &set.manifests)
    {
        message = format!("{message}; {advice}");
    }
    record_named(attempted, details, &set.name, status, message);
    if failure.is_some_and(|failed| failed.kind == ErrorKind::Infra) {
        mark(details, set, true, None);
    }
}

fn mark(
    details: &mut BTreeMap<String, SetDetail>,
    set: &ResolvedSet,
    infra: bool,
    code: Option<ErrorCode>,
) {
    if let Some(detail) = details.get_mut(&set.name) {
        detail.failure_code = code;
        detail.infra = infra;
    }
}

fn apply_command(set: &ResolvedSet) -> String {
    recovery::retry_command(core::slice::from_ref(&set.name), RetryMode::Apply)
}

fn check_failed_hint(set: &ResolvedSet, offline: bool) -> String {
    let stale = format!(
        "; if the lock is stale, refresh it with `{}`",
        apply_command(set)
    );
    if offline {
        format!("{stale}; if --offline left its inputs uncached, rerun the check without --offline")
    } else {
        stale
    }
}

fn launch_all(
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    runs: &[Run],
) -> Option<step::Failure> {
    runs.iter().find_map(|run| {
        step::failure(
            &step::label(&run.argv),
            &launch(runner, workspace, &run.argv, &run.env),
        )
    })
}

fn record_check_wrote(
    attempted: &mut Vec<SetOutcome>,
    details: &mut BTreeMap<String, SetDetail>,
    set: &ResolvedSet,
    verb: &str,
    wrote: &str,
) {
    let hint = check_wrote_hint(set);
    record_named(
        attempted,
        details,
        &set.name,
        SetStatus::Failed,
        format!("failed to {verb} {}: {wrote}{hint}", set.name),
    );
    mark(details, set, false, Some(ErrorCode::CheckWrote));
}

fn plan_target(
    workspace: &Path,
    target: &ResolvedTarget,
    invocation: &Invocation,
    mode: RunMode,
    closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    let head = invocation.bazel_head();
    match mode {
        RunMode::Update => backend::plan_configured(&backend::Request {
            workspace,
            set: &target.set,
            selection: &target.request,
            offline: invocation.offline,
            head: &head,
            closure,
        })
        .map(|plan| match plan {
            BackendPlan::Run { argv, env } => CheckPlan::Run { argv, env },
            BackendPlan::Staged(run) => CheckPlan::Staged(run),
            BackendPlan::Sequence(runs) => CheckPlan::Sequence(runs),
            BackendPlan::Noop => CheckPlan::Pinned,
        }),
        RunMode::Check => backend::check_configured(&backend::Request {
            workspace,
            set: &target.set,
            selection: &target.request,
            offline: invocation.offline,
            head: &head,
            closure,
        }),
    }
}

fn precheck(workspace: &Path, set: &ResolvedSet, mode: RunMode) -> Option<Refused> {
    let verb = mode.verb();
    let refused = |error: &dependency_sets::DependencySetsError, status, message| Refused {
        infra: error.is_read(),
        message,
        status,
    };
    if let Some(error) = set.unread.as_ref() {
        return Some(refused(
            error,
            SetStatus::Failed,
            format!("failed to {verb} {}: {error}", set.name),
        ));
    }
    if let Err(error) = dependency_sets::check_files(workspace, set, mode == RunMode::Check) {
        let create = if let dependency_sets::DependencySetsError::MissingFile { ref path, .. } =
            error
            && set.locks.contains(path)
        {
            format!("; create it with `{}`", apply_command(set))
        } else {
            String::new()
        };
        return Some(refused(
            &error,
            SetStatus::Failed,
            format!("failed to {verb} {}: {error}{create}", set.name),
        ));
    }
    if let Err(error) = dependency_sets::check_backend_settings(workspace, set)
        && (mode == RunMode::Check
            || !matches!(
                error,
                dependency_sets::DependencySetsError::StaleLock { .. }
            ))
    {
        return Some(refused(
            &error,
            settings_status(&error),
            format!("cannot {verb} {}: {error}", set.name),
        ));
    }
    if mode == RunMode::Check
        && let Err(error) = dependency_sets::check_lock_ready(workspace, set)
    {
        return Some(refused(
            &error,
            settings_status(&error),
            format!("cannot {verb} {}: {error}", set.name),
        ));
    }
    None
}

const fn settings_status(error: &dependency_sets::DependencySetsError) -> SetStatus {
    match *error {
        dependency_sets::DependencySetsError::UnsupportedSettings { .. }
        | dependency_sets::DependencySetsError::UnsupportedNpmLayout { .. }
        | dependency_sets::DependencySetsError::MissingPinnedLock { .. }
        | dependency_sets::DependencySetsError::UnsupportedMavenHub { .. }
        | dependency_sets::DependencySetsError::UnsupportedCargoHub { .. }
        | dependency_sets::DependencySetsError::UnsupportedGoLayout { .. } => {
            SetStatus::Unsupported
        }
        dependency_sets::DependencySetsError::Read { .. }
        | dependency_sets::DependencySetsError::NotUtf8 { .. }
        | dependency_sets::DependencySetsError::InvalidToml { .. }
        | dependency_sets::DependencySetsError::InvalidYaml { .. }
        | dependency_sets::DependencySetsError::Module { .. }
        | dependency_sets::DependencySetsError::InvalidName { .. }
        | dependency_sets::DependencySetsError::EscapingPath { .. }
        | dependency_sets::DependencySetsError::InvalidLock { .. }
        | dependency_sets::DependencySetsError::InvalidManifest { .. }
        | dependency_sets::DependencySetsError::DuplicateName { .. }
        | dependency_sets::DependencySetsError::ConflictingOwnership { .. }
        | dependency_sets::DependencySetsError::InvalidPackage { .. }
        | dependency_sets::DependencySetsError::MissingFile { .. }
        | dependency_sets::DependencySetsError::OutsideWorkspace { .. }
        | dependency_sets::DependencySetsError::StaleLock { .. }
        | dependency_sets::DependencySetsError::InvalidRepository { .. }
        | dependency_sets::DependencySetsError::Hubs { .. } => SetStatus::Failed,
    }
}

fn closure_for(set: &ResolvedSet, tools: &mut UvTools<'_>, rejected: bool) -> UvClosure {
    match set.ecosystem {
        Ecosystem::Uv if !rejected => tools.closure(),
        Ecosystem::Cargo if !rejected => tools.cargo_closure(),
        Ecosystem::Uv
        | Ecosystem::Npm
        | Ecosystem::Apt
        | Ecosystem::Deno
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Cargo
        | Ecosystem::Maven
        | Ecosystem::Nuget
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep
        | Ecosystem::Terraform => UvClosure::default(),
    }
}

fn check_wrote_hint(set: &ResolvedSet) -> String {
    match set.ecosystem {
        Ecosystem::Cargo => format!("; refresh Cargo.lock with `{}` instead", apply_command(set)),
        Ecosystem::Maven => {
            "; the maven.install lock_file must be listed in the set's locks".to_owned()
        }
        Ecosystem::Uv
        | Ecosystem::Npm
        | Ecosystem::Apt
        | Ecosystem::Deno
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Nuget
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep
        | Ecosystem::Terraform => String::new(),
    }
}

fn launch(
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    argv: &[String],
    extra: &[(String, String)],
) -> io::Result<dx_process::ChildStatus> {
    launch_with(runner, workspace, argv, extra, &network_env())
}

fn launch_with(
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    argv: &[String],
    extra: &[(String, String)],
    network: &[(String, String)],
) -> io::Result<dx_process::ChildStatus> {
    let mut env_refs: Vec<(&str, &str)> = extra
        .iter()
        .map(|key_row| {
            let (ref key, ref value) = *key_row;
            (key.as_str(), value.as_str())
        })
        .collect();
    let bazel = backend::runs_bazel(argv);
    let windows_env = if bazel { Vec::new() } else { windows_env() };
    for key_row in &windows_env {
        let (key, ref value) = *key_row;
        env_refs.push((key, value.as_str()));
    }
    if bazel {
        runner.run(argv, workspace, &env_refs)
    } else {
        env_refs.extend(
            network
                .iter()
                .map(|pair| (pair.0.as_str(), pair.1.as_str())),
        );
        runner.run_hermetic(argv, workspace, &env_refs)
    }
}

fn run_staged(
    outcomes: &mut Outcomes,
    target: &ResolvedTarget,
    run: &StagedRun,
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    mode: RunMode,
) {
    let Outcomes {
        ref mut attempted,
        ref mut details,
    } = *outcomes;
    let set = &target.set;
    let verb = mode.verb();
    let mut launch_tool = |argv: &[String], env: &[(String, String)]| {
        let guarded = (mode == RunMode::Check).then(|| guard::guard_set(workspace, set));
        let launched = launch(runner, workspace, argv, env);
        ToolRun {
            launched,
            wrote: guarded.and_then(|files| files.restore(workspace).summary()),
        }
    };
    let differing = match run_staged_core(run, workspace, &set.name, verb, &mut launch_tool) {
        Ok(differing) => differing,
        Err(StagedError { code, error }) => {
            record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Failed,
                error.message().to_owned(),
            );
            mark(details, set, error.kind() == ErrorKind::Infra, code);
            return;
        }
    };
    let ok = match mode {
        RunMode::Check if differing.is_empty() => (SetStatus::Current, current_line(set)),
        RunMode::Check => {
            let paths: Vec<&str> = differing
                .iter()
                .map(|rel_row| {
                    let (ref rel, _) = *rel_row;
                    rel.as_str()
                })
                .collect();
            record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Failed,
                format!(
                    "failed to {verb} {}: stale generated locks: {}; run `{}`",
                    set.name,
                    paths.join(", "),
                    apply_command(set)
                ),
            );
            return;
        }
        RunMode::Update => match write_raising(set, &target.request, workspace, differing) {
            Ok(line) => (SetStatus::Updated, line),
            Err(error) => {
                record_named(
                    attempted,
                    details,
                    &set.name,
                    SetStatus::Failed,
                    format!("failed to {verb} {}: {error}", set.name),
                );
                mark(details, set, error.kind() == ErrorKind::Infra, None);
                return;
            }
        },
    };
    let guarded = (mode == RunMode::Check).then(|| guard::guard_set(workspace, set));
    let failure = launch_all(runner, workspace, &run.refresh);
    let (status, message) = runner_status(failure.as_ref(), verb, &set.name, ok);
    if let Some(wrote) = guarded.and_then(|files| files.restore(workspace).summary()) {
        record_check_wrote(attempted, details, set, verb, &wrote);
        return;
    }
    record_named(attempted, details, &set.name, status, message);
    if failure.is_some_and(|failed| failed.kind == ErrorKind::Infra) {
        mark(details, set, true, None);
    }
}

fn write_raising(
    set: &ResolvedSet,
    request: &Selection,
    workspace: &Path,
    differing: Vec<Differing>,
) -> Result<String, DxError> {
    let line = differing
        .iter()
        .filter(|(rel, _)| !set.locks.contains(rel))
        .fold(success_line(set, request), |line, (rel, _)| {
            format!("{line}; raised the go line in {rel}")
        });
    write_outputs(workspace, differing).map(|()| line)
}

fn display_summary(resolved: &[ResolvedTarget], mode: RunMode) -> String {
    let command = match mode {
        RunMode::Update => "Running update for",
        RunMode::Check => "Running update --check for",
    };
    let mut parts = Vec::new();
    for target in resolved {
        match target.request {
            Selection::Full => parts.push(target.set.name.clone()),
            Selection::Packages(ref packages) => {
                for package in packages {
                    parts.push(format!("{}:{package}", target.set.name));
                }
            }
        }
    }
    format!("{command} {}", parts.join(", "))
}

fn settle_unchanged(
    outcomes: &mut Outcomes,
    resolved: &[ResolvedTarget],
    changed: &BTreeMap<String, Vec<String>>,
) {
    for target in resolved {
        let set = &target.set;
        if changed.get(&set.name).is_none_or(Vec::is_empty) {
            for outcome in &mut outcomes.attempted {
                if outcome.set == set.name && outcome.status == SetStatus::Updated {
                    outcome.status = SetStatus::Current;
                    if let Some(detail) = outcomes.details.get_mut(&set.name) {
                        detail.message = current_line(set);
                    }
                }
            }
        }
    }
}

fn current_line(set: &ResolvedSet) -> String {
    format!("{} lockfile current ({})", set.name, set.locks.join(", "))
}

fn pinned_line(set: &ResolvedSet) -> String {
    format!("{} pins are manual; nothing to resolve", set.name)
}

fn success_line(set: &ResolvedSet, request: &Selection) -> String {
    match *request {
        Selection::Full => format!("updated {} ({})", set.name, set.locks.join(", ")),
        Selection::Packages(ref packages) => {
            let selections: Vec<String> = packages
                .iter()
                .map(|package| format!("{}:{package}", set.name))
                .collect();
            format!(
                "updated {} ({})",
                selections.join(", "),
                set.locks.join(", ")
            )
        }
    }
}

#[cfg(test)]
#[path = "update_consumer_tests.rs"]
mod tests;
