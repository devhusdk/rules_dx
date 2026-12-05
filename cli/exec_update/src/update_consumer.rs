use super::{
    RunMode, SetDetail, SlotGate, record_backend_error, record_named, runner_status,
    unavailable_message,
};
use crate::staged::{StagedError, ToolRun, run_staged_core, write_outputs};
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets::{self, Ecosystem, ResolvedSet, ResolvedTarget, Selection};
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, frozen_summary, offline_summary, pre_exec, windows_env,
};
use dx_exec_core::failure;
use dx_exec_reports::pinned_tool::QueryBazel;
use dx_exec_reports::uv_tools::UvTools;
use dx_path::workspace;
use dx_plan::args::Invocation;
use dx_plan::slots::Phase;
use dx_plan::slots::Stop;
use dx_process::root_lock;
use dx_update::backend;
use dx_update::backend::BackendError;
use dx_update::backend::BackendPlan;
use dx_update::backend::CheckPlan;
use dx_update::backend::Run;
use dx_update::backend::StagedRun;
use dx_update::backend::UvClosure;
use dx_update::outcome::SetOutcome;
use dx_update::outcome::SetStatus;
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

#[derive(Default)]
struct Outcomes {
    attempted: Vec<SetOutcome>,
    details: BTreeMap<String, SetDetail>,
}

type GuardedFile = (String, Option<PathBuf>, Option<Vec<u8>>);

struct CheckGuard {
    files: Vec<GuardedFile>,
}

impl CheckGuard {
    fn restore(self, workspace: &Path) -> Option<Vec<String>> {
        let mut wrote = Vec::new();
        for (rel, stored, before) in self.files {
            let Some(stored_next) = stored else {
                continue;
            };
            let now = workspace::resolve_target_in_workspace(workspace, &rel);
            if now.as_ref().ok() != Some(&stored_next) {
                let link = workspace.join(&rel);
                if fs::symlink_metadata(&link)
                    .is_ok_and(|metadata| metadata.file_type().is_symlink())
                    && let Err(error) = fs::remove_file(&link)
                {
                    tracing::warn!(%error, path = %link.display(), "cannot remove the escaping link");
                }
                if let Some(ref bytes) = before
                    && let Err(error) = dx_atomic_fs::write_atomic(&stored_next, bytes)
                {
                    tracing::warn!(%error, path = %stored_next.display(), "cannot restore the checked file");
                }
                wrote.push(rel);
                continue;
            }
            if fs::read(&stored_next).ok() == before {
                continue;
            }
            if let Err(error) = match before {
                Some(ref bytes) => dx_atomic_fs::write_atomic(&stored_next, bytes),
                None => fs::remove_file(&stored_next),
            } {
                tracing::warn!(%error, path = %stored_next.display(), "cannot restore the checked file");
            }
            wrote.push(rel);
        }
        (!wrote.is_empty()).then_some(wrote)
    }

    fn take(workspace: &Path, set: &ResolvedSet) -> Self {
        let mut paths: Vec<&String> = set.manifests.iter().chain(set.locks.iter()).collect();
        paths.sort();
        paths.dedup();
        Self {
            files: paths
                .into_iter()
                .map(|rel| {
                    let resolved = workspace::resolve_target_in_workspace(workspace, rel).ok();
                    let before = resolved.as_ref().and_then(|path| fs::read(path).ok());
                    (rel.clone(), resolved, before)
                })
                .collect(),
        }
    }
}

pub(super) fn execute_configured(
    invocation: &Invocation,
    env: Env<'_>,
    registry: &dependency_sets::Registry,
    verbose: bool,
    mode: RunMode,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        out,
        err,
        temp_dir: _,
        pid: _,
        nonce: _,
        ci: _,
        audit_today: _,
        actions: _,
        proc_root: _,
        edit_commit_json: _,
    } = env;
    let resolved = match dependency_sets::resolve(registry, &invocation.targets) {
        Ok(resolved) => resolved,
        Err(error) => return pre_exec(invocation.output, out, err, &error.to_string()),
    };
    let summary = frozen_summary(
        offline_summary(display_summary(&resolved, mode), invocation.offline),
        invocation.frozen,
    );
    if invocation.output == dx_output::OutputMode::Json {
        if let Err(exit) = emit_built(
            out,
            dx_output::command_started(invocation.command.name(), mode.mode_text()),
        ) {
            return exit;
        }
    } else if verbose && let Err(exit) = check_stdout_write(writeln!(out, "{summary}")) {
        return exit;
    }
    let mut outcomes = Outcomes::default();
    let mut gate = SlotGate {
        err: &mut *err,
        events: &mut *out,
        phase: Phase::new(invocation.command),
        busy: None,
    };
    let bazel = QueryBazel {
        query_runner,
        workspace,
        startup: &invocation.bazel_startup_options,
    };
    let mut tools = UvTools::new(runner, &bazel, invocation.offline);
    for target in &resolved {
        if let Err(stop) = run_configured_target(
            &mut outcomes,
            target,
            runner,
            &mut tools,
            workspace,
            invocation,
            &mut gate,
        ) {
            drop(gate);
            return failure::slot_stop(invocation.output, out, err, stop);
        }
    }
    let refresh_failure = if invocation.applies()
        && !invocation.offline
        && !invocation.frozen
        && outcomes
            .attempted
            .iter()
            .any(|outcome| outcome.status == SetStatus::Updated)
    {
        root_lock::refresh(runner, workspace, &invocation.bazel_head()).err()
    } else {
        None
    };
    gate.phase.release();
    drop(gate);
    let selected: Vec<String> = resolved
        .iter()
        .map(|target| target.set.name.clone())
        .collect();
    let locks: BTreeMap<String, Vec<String>> = resolved
        .iter()
        .map(|target| (target.set.name.clone(), target.set.locks.clone()))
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
        locks,
        refresh_failure: refresh_failure
            .map(|error| format!("{} not refreshed: {error}", root_lock::ROOT_LOCK)),
    })
}

fn stop_of(gate: &mut SlotGate<'_>, code: i32) -> Stop {
    gate.busy.take().map_or(Stop::Signal(code), Stop::Busy)
}

fn run_configured_target(
    outcomes: &mut Outcomes,
    target: &ResolvedTarget,
    runner: &dyn dx_process::Runner,
    tools: &mut UvTools<'_>,
    workspace: &Path,
    invocation: &Invocation,
    gate: &mut SlotGate<'_>,
) -> Result<(), Stop> {
    let Outcomes {
        ref mut attempted,
        ref mut details,
    } = *outcomes;
    let mode = RunMode::of(invocation);
    let set = &target.set;
    let verb = mode.verb();
    if let Some((status, message)) = precheck(workspace, set, mode) {
        record_named(attempted, details, &set.name, status, message);
        return Ok(());
    }
    if let Some(error) = backend::host_env_refusal(set, mode == RunMode::Check, &|key| {
        env::var_os(key).is_some()
    }) {
        record_backend_error(attempted, details, &error, verb, &set.name);
        return Ok(());
    }
    let rejected = mode == RunMode::Update && (invocation.offline || invocation.frozen);
    let closure = closure_for(set.ecosystem, tools, rejected);
    let planned = plan_target(workspace, target, invocation, mode, &closure);
    let runs = match planned {
        Err(error) => {
            record_backend_error(attempted, details, &error, verb, &set.name);
            return Ok(());
        }
        Ok(CheckPlan::Pinned) => {
            record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Pinned,
                pinned_line(set),
            );
            return Ok(());
        }
        Ok(CheckPlan::Unavailable) => {
            record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Unsupported,
                unavailable_message(&set.name),
            );
            return Ok(());
        }
        Ok(CheckPlan::Staged(run)) => {
            return run_staged(outcomes, target, &run, runner, workspace, mode, gate);
        }
        Ok(CheckPlan::Run { argv, env }) => {
            vec![Run { argv, env }]
        }
        Ok(CheckPlan::Sequence(runs)) => runs,
    };
    let bazel = runs.iter().any(|run| backend::runs_bazel(&run.argv));
    let guarded = (mode == RunMode::Check && bazel).then(|| CheckGuard::take(workspace, set));
    let launched = launch_all(gate, runner, workspace, &runs)?;
    let ok = match mode {
        RunMode::Update => (SetStatus::Updated, success_line(set, &target.request)),
        RunMode::Check => (SetStatus::Current, current_line(set)),
    };
    let (status, message) = runner_status(launched, verb, &set.name, ok);
    if let Some(wrote) = guarded.and_then(|guard| guard.restore(workspace)) {
        record_check_wrote(attempted, details, set, verb, &wrote);
        return Ok(());
    }
    record_named(attempted, details, &set.name, status, message);
    Ok(())
}

fn launch_all(
    gate: &mut SlotGate<'_>,
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    runs: &[Run],
) -> Result<io::Result<dx_process::ChildStatus>, Stop> {
    let mut launched = Ok(dx_process::ChildStatus::exited(0));
    for run in runs {
        if let Err(code) = gate.before(&run.argv) {
            return Err(stop_of(gate, code));
        }
        launched = launch(gate, runner, workspace, &run.argv, &run.env);
        if !matches!(&launched, Ok(status) if status.code == Some(0i32)) {
            break;
        }
    }
    Ok(launched)
}

fn record_check_wrote(
    attempted: &mut Vec<SetOutcome>,
    details: &mut BTreeMap<String, SetDetail>,
    set: &ResolvedSet,
    verb: &str,
    wrote: &[String],
) {
    let hint = check_wrote_hint(set.ecosystem);
    record_named(
        attempted,
        details,
        &set.name,
        SetStatus::Failed,
        format!(
            "failed to {verb} {}: check_wrote: {} (restored){hint}",
            set.name,
            wrote.join(", ")
        ),
    );
    if let Some(detail) = details.get_mut(&set.name) {
        detail.failure_code = Some("check_wrote");
    }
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
        RunMode::Update => backend::plan_configured(
            workspace,
            &target.set,
            &target.request,
            invocation.offline,
            invocation.frozen,
            &head,
            closure,
        )
        .map(|plan| match plan {
            BackendPlan::Run { argv, env } => CheckPlan::Run { argv, env },
            BackendPlan::Staged(run) => CheckPlan::Staged(run),
            BackendPlan::Sequence(runs) => CheckPlan::Sequence(runs),
            BackendPlan::Noop => CheckPlan::Pinned,
        }),
        RunMode::Check => backend::check_configured(
            workspace,
            &target.set,
            &target.request,
            invocation.offline,
            invocation.frozen,
            &head,
            closure,
        ),
    }
}

fn precheck(workspace: &Path, set: &ResolvedSet, mode: RunMode) -> Option<(SetStatus, String)> {
    let verb = mode.verb();
    if let Err(error) = dependency_sets::check_files(workspace, set, mode == RunMode::Check) {
        return Some((
            SetStatus::Failed,
            format!("failed to {verb} {}: {error}", set.name),
        ));
    }
    if let Err(error) = dependency_sets::check_backend_settings(workspace, set) {
        return Some((
            settings_status(&error),
            format!("cannot {verb} {}: {error}", set.name),
        ));
    }
    if mode == RunMode::Check
        && let Err(error) = dependency_sets::check_lock_ready(workspace, set)
    {
        return Some((
            SetStatus::Unsupported,
            format!("cannot {verb} {}: {error}", set.name),
        ));
    }
    None
}

fn settings_status(error: &dependency_sets::DependencySetsError) -> SetStatus {
    match *error {
        dependency_sets::DependencySetsError::UnsupportedSettings { detail: _, name: _ }
        | dependency_sets::DependencySetsError::UnsupportedNpmLayout {
            detail: _,
            dir: _,
            name: _,
        }
        | dependency_sets::DependencySetsError::MissingPinnedLock {
            ecosystem: _,
            name: _,
            path: _,
        }
        | dependency_sets::DependencySetsError::UnsupportedMavenHub {
            detail: _,
            name: _,
            repository: _,
        }
        | dependency_sets::DependencySetsError::UnsupportedCargoHub {
            detail: _,
            name: _,
            repository: _,
        }
        | dependency_sets::DependencySetsError::UnsupportedGoLayout { detail: _, name: _ } => {
            SetStatus::Unsupported
        }
        dependency_sets::DependencySetsError::Read { detail: _, rel: _ }
        | dependency_sets::DependencySetsError::NotUtf8 { detail: _, rel: _ }
        | dependency_sets::DependencySetsError::InvalidToml { detail: _, rel: _ }
        | dependency_sets::DependencySetsError::Module { detail: _ }
        | dependency_sets::DependencySetsError::InvalidName { name: _ }
        | dependency_sets::DependencySetsError::EscapingPath { name: _, path: _ }
        | dependency_sets::DependencySetsError::InvalidManifest {
            ecosystem: _,
            name: _,
            path: _,
            want: _,
        }
        | dependency_sets::DependencySetsError::DuplicateName { name: _ }
        | dependency_sets::DependencySetsError::ConflictingOwnership { names: _, path: _ }
        | dependency_sets::DependencySetsError::UnknownSelector {
            names: _,
            selector: _,
        }
        | dependency_sets::DependencySetsError::InvalidPackage {
            package: _,
            reason: _,
            set: _,
        }
        | dependency_sets::DependencySetsError::NoOwningSet { names: _, scope: _ }
        | dependency_sets::DependencySetsError::MissingFile {
            name: _,
            path: _,
            rel: _,
        }
        | dependency_sets::DependencySetsError::OutsideWorkspace {
            name: _,
            path: _,
            rel: _,
        }
        | dependency_sets::DependencySetsError::StaleJuliaLock {
            detail: _,
            lock: _,
            name: _,
        }
        | dependency_sets::DependencySetsError::StaleCpanLock {
            detail: _,
            lock: _,
            name: _,
        }
        | dependency_sets::DependencySetsError::StaleCabalLock {
            detail: _,
            lock: _,
            name: _,
        }
        | dependency_sets::DependencySetsError::InvalidRepository {
            name: _,
            repository: _,
        }
        | dependency_sets::DependencySetsError::Hubs { detail: _ } => SetStatus::Failed,
    }
}

fn closure_for(ecosystem: Ecosystem, tools: &mut UvTools<'_>, rejected: bool) -> UvClosure {
    match ecosystem {
        Ecosystem::Uv if !rejected => tools.closure(),
        Ecosystem::Npm => UvClosure {
            yarn: env::var(backend::YARN_BIN_VAR).ok(),
            npm: env::var(backend::NPM_BIN_VAR).ok(),
            ..Default::default()
        },
        Ecosystem::Uv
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
        | Ecosystem::Bicep => UvClosure::default(),
    }
}

fn check_wrote_hint(ecosystem: Ecosystem) -> &'static str {
    match ecosystem {
        Ecosystem::Cargo => {
            "; declare `lockfile` in crate.from_cargo and list it in the set's locks"
        }
        Ecosystem::Maven => {
            "; the maven.install lock_file must be listed in the set's locks and MODULE.bazel must not change"
        }
        Ecosystem::Uv
        | Ecosystem::Npm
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
        | Ecosystem::Bicep => "",
    }
}

fn launch(
    gate: &mut SlotGate<'_>,
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    argv: &[String],
    extra: &[(String, String)],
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
        match gate.phase.slot() {
            Some(slot) => dx_process::Runner::run(&slot.runner(runner), argv, workspace, &env_refs),
            None => runner.run(argv, workspace, &env_refs),
        }
    } else {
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
    gate: &mut SlotGate<'_>,
) -> Result<(), Stop> {
    use dx_update::outcome::SetStatus;
    let Outcomes {
        ref mut attempted,
        ref mut details,
    } = *outcomes;
    let set = &target.set;
    let verb = mode.verb();
    let mut launch_tool = |argv: &[String], env: &[(String, String)]| {
        gate.before(argv)?;
        let guarded = (mode == RunMode::Check).then(|| CheckGuard::take(workspace, set));
        let launched = launch(gate, runner, workspace, argv, env);
        Ok(ToolRun {
            launched,
            wrote: guarded.and_then(|guard| guard.restore(workspace)),
        })
    };
    let differing = match run_staged_core(run, workspace, &set.name, verb, &mut launch_tool) {
        Ok(differing) => differing,
        Err(StagedError::Exit(code)) => return Err(stop_of(gate, code)),
        Err(StagedError::Failed { message, code }) => {
            record_named(attempted, details, &set.name, SetStatus::Failed, message);
            if let Some(code_next) = code
                && let Some(detail) = details.get_mut(&set.name)
            {
                detail.failure_code = Some(code_next);
            }
            return Ok(());
        }
    };
    match mode {
        RunMode::Check => {
            if differing.is_empty() {
                record_named(
                    attempted,
                    details,
                    &set.name,
                    SetStatus::Current,
                    current_line(set),
                );
            } else {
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
                        "failed to {verb} {}: stale generated locks: {}; run `dx update {}`",
                        set.name,
                        paths.join(", "),
                        set.name
                    ),
                );
            }
        }
        RunMode::Update => match write_outputs(workspace, differing) {
            Ok(()) => record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Updated,
                success_line(set, &target.request),
            ),
            Err(error) => record_named(
                attempted,
                details,
                &set.name,
                SetStatus::Failed,
                format!("failed to {verb} {}: {error}", set.name),
            ),
        },
    }
    Ok(())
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
