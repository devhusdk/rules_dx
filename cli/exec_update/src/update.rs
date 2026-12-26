#[path = "update_consumer.rs"]
mod update_consumer;
use super::guard::{ApplyGuard, Rollback};
use super::{step, update_add_missing, update_outdated, update_prune, update_unused};
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Registry;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, ErrorKind, Location};
use dx_exec_core::common::{
    Env, PhaseKind, PhaseRun, check_stdout_write, dependency_sets_failed, emit_built, emit_event,
    report_dx_error,
};
use dx_exec_core::failure::{Failure, report_failure};
use dx_exec_generate::execute_generate_phase;
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, error_event, located_event,
    notice_event, with_correlation,
};
use dx_plan::args::{Command, CommonOptions, GenerateRequest, Invocation, OperationMode};
use dx_plan::resolve::QueryRunner;
use dx_process::root_lock;
use dx_update::backend::BackendError;
use dx_update::discover::Fetch;
use dx_update::outcome;
use dx_update::outcome::ReportedOutcome;
use dx_update::outcome::ReportedStatus;
use dx_update::outcome::SetOutcome;
use dx_update::outcome::SetStatus;
use dx_update::outcome::UpdateReport;
use dx_update::recovery;
use dx_update::recovery::RecoveryPlan;
use dx_update::recovery::RetryMode;
use dx_update::report;
use std::io::{self, Write};

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunMode {
    Check,
    Update,
}

impl RunMode {
    const fn command_text(self) -> &'static str {
        match self {
            Self::Update | Self::Check => "dx update",
        }
    }

    const fn mode_text(self) -> &'static str {
        match self {
            Self::Update => "default",
            Self::Check => "check",
        }
    }

    fn of(invocation: &Invocation) -> Self {
        if invocation.applies() {
            Self::Update
        } else {
            Self::Check
        }
    }

    const fn retry_mode(self) -> RetryMode {
        match self {
            Self::Update => RetryMode::Apply,
            Self::Check => RetryMode::Check,
        }
    }

    const fn verb(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Check => "check",
        }
    }
}

struct FinishUpdate<'input> {
    attempted: Vec<SetOutcome>,
    changed: BTreeMap<String, Vec<String>>,
    details: BTreeMap<String, SetDetail>,
    err: &'input mut dyn Write,
    invocation: &'input Invocation,
    mode: RunMode,
    out: &'input mut dyn Write,
    packages: BTreeMap<String, Vec<String>>,
    refresh_failure: Option<DxError>,
    selected: Vec<String>,
    verbose: bool,
}

pub(super) struct SetDetail {
    failure_code: Option<ErrorCode>,
    infra: bool,
    location: Option<Location>,
    message: String,
}

type Status = (SetStatus, String);

pub(crate) fn execute_update(invocation: &Invocation, env: Env<'_>) -> i32 {
    debug_assert!(
        invocation.command == Command::Update,
        "update dispatch guards commands"
    );
    let verbose = invocation.chatty();
    let registry = match dependency_sets::load(env.workspace) {
        Ok(Some(registry)) => registry,
        Ok(None) => {
            let failure = no_sets(env.workspace);
            return report_failure(invocation.output, env.out, env.err, &failure);
        }
        Err(error) => {
            return dependency_sets_failed(invocation.output, env.out, env.err, &error);
        }
    };
    if !invocation.applies() {
        return update_consumer::execute_configured(invocation, env, &registry, None, verbose);
    }
    let generated = |err: &mut dyn Write| {
        let request = check_request(invocation);
        let mut unread = io::sink();
        let phase = Env {
            err,
            out: &mut unread,
            ..env
        };
        generated_state(execute_generate_phase(&request, phase))
    };
    let edited = edit_or_restore(
        invocation,
        env.workspace,
        env.query_runner,
        &registry,
        &generated,
        env.out,
        env.err,
    );
    match edited {
        Ok(guard) => {
            update_consumer::execute_configured(invocation, env, &registry, Some(&guard), verbose)
        }
        Err(code) => code,
    }
}

fn edit_or_restore(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    registry: &Registry,
    generated: Generated<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<ApplyGuard, i32> {
    let guard = match dependency_sets::resolve(registry, &invocation.targets) {
        Ok(resolved) => ApplyGuard::take(workspace, &resolved),
        Err(error) => return Err(dependency_sets_failed(invocation.output, out, err, &error)),
    };
    let edited = edit_manifests(
        invocation,
        workspace,
        query_runner,
        registry,
        generated,
        out,
        err,
    );
    if let Err(code) = edited {
        report_restored(err, &guard.restore_all(workspace));
        return Err(code);
    }
    Ok(guard)
}

type Generated<'input> = &'input dyn Fn(&mut dyn Write) -> Result<(), DxError>;

fn check_request(invocation: &Invocation) -> GenerateRequest {
    GenerateRequest {
        bazel_options: invocation.quiet_bazel_options(),
        bazel_startup_options: invocation.bazel_startup_options.clone(),
        common: CommonOptions {
            output: OutputMode::Text { quiet: true },
            quiet: true,
            reports: Vec::new(),
            ..invocation.common_options()
        },
        mode: OperationMode::Check,
        targets: Vec::new(),
        workspace: invocation.workspace.clone(),
    }
}

fn generated_state(run: PhaseRun) -> Result<(), DxError> {
    if run.code == dx_error::EXIT_SUCCESS {
        return Ok(());
    }
    if run.kind == PhaseKind::Findings {
        return Err(DxError::failure(
            "dx generate has pending changes, so unused packages are unknown; no manifest was changed. Run dx generate --apply first.",
        ));
    }
    let kind = if run.code >= dx_error::EXIT_INFRA {
        ErrorKind::Infra
    } else {
        ErrorKind::Failure
    };
    Err(DxError::new(
        kind,
        "dx generate failed, so unused packages are unknown; no manifest was changed. Run dx generate to see why.",
    ))
}

fn edit_manifests(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    registry: &Registry,
    generated: Generated<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    if invocation.prune {
        prune_unused(
            invocation,
            workspace,
            query_runner,
            registry,
            generated,
            out,
            err,
        )?;
    }
    let fetch = update_outdated::registry_fetch(workspace, &invocation.bazel_head());
    if invocation.add_missing {
        add_missing(
            invocation,
            workspace,
            query_runner,
            registry,
            &fetch,
            out,
            err,
        )?;
    }
    if !invocation.offline {
        add_named(invocation, workspace, registry, &fetch, out, err)?;
    }
    Ok(())
}

fn report_restored(err: &mut dyn Write, rollback: &Rollback) {
    if let Some(summary) = rollback.summary() {
        dx_output::write_stderr(err, format_args!("dx: update_restored: {summary}\n"));
    }
}

pub(super) fn no_sets(workspace: &Path) -> Failure {
    let unlocked = match dx_adopt::unlocked_manifests(workspace) {
        Ok(unlocked) => unlocked,
        Err(error) => {
            let message = format!("lock hubs not read: {error}");
            return Failure {
                message,
                ..Failure::dependency_sets(&error.into())
            };
        }
    };
    if unlocked.is_empty() {
        Failure::invalid_arguments("no dependency sets")
    } else {
        Failure::invalid_arguments(&format!(
            "no lock yet for {}; run dx generate --apply",
            unlocked.join(", ")
        ))
    }
}

fn prune_unused(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    registry: &Registry,
    generated: Generated<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let resolved = match dependency_sets::resolve(registry, &invocation.targets) {
        Ok(resolved) => resolved,
        Err(error) => return Err(dependency_sets_failed(invocation.output, out, err, &error)),
    };
    let pruned = update_unused::find(
        workspace,
        &resolved,
        query_runner,
        &invocation.bazel_startup_options,
    )
    .and_then(|found| {
        for item in &found.unchecked {
            dx_output::write_stderr(err, format_args!("dx: update_unchecked: {item}\n"));
        }
        if found.unused.is_empty() {
            return Ok(update_prune::Pruned::default());
        }
        generated(err)?;
        update_prune::prune(workspace, &found.unused)
    });
    match pruned {
        Ok(update_prune::Pruned { refused, removed }) => {
            for item in removed {
                dx_output::write_stderr(
                    err,
                    format_args!(
                        "dx: update_pruned: {}: {} (removed from {}:{}){}\n",
                        item.set,
                        item.name,
                        item.manifest,
                        item.line,
                        item.pruned_advice()
                    ),
                );
            }
            for item in refused {
                dx_output::write_stderr(
                    err,
                    format_args!(
                        "dx: update_unpruned: {}: {} ({}:{}): the entry shares its line with others or spans several lines; remove it by hand\n",
                        item.set, item.name, item.manifest, item.line
                    ),
                );
            }
            Ok(())
        }
        Err(error) => Err(report_dx_error(
            invocation.output,
            out,
            err,
            ErrorCode::UpdateFailed,
            &error,
        )),
    }
}

fn add_missing(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    registry: &Registry,
    fetch: &dyn Fetch,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let resolved = match dependency_sets::resolve(registry, &invocation.targets) {
        Ok(resolved) => resolved,
        Err(error) => return Err(dependency_sets_failed(invocation.output, out, err, &error)),
    };
    report_added(
        invocation,
        update_add_missing::add_missing(
            workspace,
            &resolved,
            fetch,
            query_runner,
            &invocation.bazel_startup_options,
        ),
        out,
        err,
    )
}

fn add_named(
    invocation: &Invocation,
    workspace: &Path,
    registry: &Registry,
    fetch: &dyn Fetch,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let resolved = match dependency_sets::resolve(registry, &invocation.targets) {
        Ok(resolved) => resolved,
        Err(error) => return Err(dependency_sets_failed(invocation.output, out, err, &error)),
    };
    report_added(
        invocation,
        update_add_missing::add_named(workspace, &resolved, fetch),
        out,
        err,
    )
}

fn report_added(
    invocation: &Invocation,
    added: Result<Vec<update_add_missing::Added>, DxError>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    match added {
        Ok(added_next) => {
            for item in added_next {
                dx_output::write_stderr(
                    err,
                    format_args!(
                        "dx: update_added: {}: {} {} (added to {})\n",
                        item.set, item.name, item.version, item.manifest
                    ),
                );
            }
            Ok(())
        }
        Err(error) => Err(report_dx_error(
            invocation.output,
            out,
            err,
            ErrorCode::UpdateFailed,
            &error,
        )),
    }
}

fn finish_update(finish: FinishUpdate<'_>) -> i32 {
    let FinishUpdate {
        invocation,
        out,
        err,
        selected,
        attempted,
        mut details,
        verbose,
        mode,
        changed,
        packages,
        refresh_failure,
    } = finish;
    let depends: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut report = match outcome::aggregate(&selected, &attempted, &depends) {
        Ok(report) => report,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::UpdateFailed,
                &DxError::failure(error.to_string()),
            );
        }
    };
    let recovery = recovery::plan(&report, mode.retry_mode(), &changed, &packages);
    if let Some(failure) = refresh_failure {
        let set = root_lock::ROOT_LOCK.to_owned();
        report.outcomes.push(ReportedOutcome {
            set: set.clone(),
            status: ReportedStatus::Failed,
        });
        report.overall_failure = true;
        let _unused1 = details.insert(
            set,
            SetDetail {
                message: failure.message().to_owned(),
                failure_code: None,
                infra: failure.kind() == ErrorKind::Infra,
                location: failure.location().cloned(),
            },
        );
    }
    let exit = if details.values().any(|detail| detail.infra) {
        dx_error::EXIT_INFRA
    } else {
        report::exit_code(&report)
    };
    let emitted = if invocation.output == OutputMode::Json {
        emit_update_json(
            out,
            err,
            &report,
            &details,
            verbose,
            recovery.as_ref(),
            exit,
        )
    } else {
        emit_update_text(
            out,
            err,
            &report,
            &details,
            verbose,
            recovery.as_ref(),
            mode,
        )
    };
    emitted.err().unwrap_or(exit)
}

pub(super) fn record_named(
    attempted: &mut Vec<SetOutcome>,
    details: &mut BTreeMap<String, SetDetail>,
    name: &str,
    status: SetStatus,
    message: String,
) {
    attempted.push(SetOutcome {
        set: name.to_owned(),
        status,
    });
    let _unused2 = details.insert(
        name.to_owned(),
        SetDetail {
            message,
            failure_code: None,
            infra: false,
            location: None,
        },
    );
}

pub(super) fn record_backend_error(
    attempted: &mut Vec<SetOutcome>,
    details: &mut BTreeMap<String, SetDetail>,
    error: &BackendError,
    verb: &str,
    name: &str,
) {
    let (status, message) = backend_error_status(error, verb, name);
    let failure_code = (status == SetStatus::Failed).then(|| error.code());
    record_named(attempted, details, name, status, message);
    if let Some(detail) = details.get_mut(name) {
        detail.failure_code = failure_code;
        detail.infra = matches!(*error, BackendError::Read { .. });
        detail.location = error.location().cloned();
    }
}

pub(super) fn unavailable_message(name: &str) -> String {
    format!(
        "cannot check {name}: no check tool is set up for it; refresh with `dx update --apply {name}`"
    )
}

fn backend_error_status(error: &BackendError, verb: &str, name: &str) -> Status {
    match *error {
        BackendError::Unsupported { .. } => (
            SetStatus::Unsupported,
            format!("cannot {verb} {name}: {error}"),
        ),
        BackendError::OfflineRequired { .. }
        | BackendError::NonUtf8Path { .. }
        | BackendError::BackendUnavailable { .. }
        | BackendError::NoCacheDir { .. }
        | BackendError::Read { .. }
        | BackendError::Graph { .. }
        | BackendError::Hubs { .. } => (
            SetStatus::Failed,
            format!("failed to {verb} {name}: {error}"),
        ),
    }
}

fn runner_status(failure: Option<&step::Failure>, verb: &str, name: &str, ok: Status) -> Status {
    failure.map_or(ok, |failed| {
        (
            SetStatus::Failed,
            format!("failed to {verb} {name}: {}", failed.text),
        )
    })
}

fn emit_settled_json(
    out: &mut dyn Write,
    status: ReportedStatus,
    set_name: &str,
    details: &BTreeMap<String, SetDetail>,
    correlation: &str,
) -> Result<(), i32> {
    let (code, fallback) = match status {
        ReportedStatus::Current => (
            NoticeCode::UpdateSetCurrent,
            format!("{set_name} lockfile current"),
        ),
        ReportedStatus::Updated
        | ReportedStatus::Pinned
        | ReportedStatus::Unsupported
        | ReportedStatus::Failed
        | ReportedStatus::Blocked => (
            NoticeCode::UpdateSetPinned,
            format!("{set_name} pins are manual; nothing to resolve"),
        ),
    };
    let message = details
        .get(set_name)
        .map_or(fallback, |detail| detail.message.clone());
    emit_built(
        out,
        notice_event(&NoticeEvent {
            related_command: Some("update".to_owned()),
            scope: Some(vec![set_name.to_owned()]),
            ..NoticeEvent::info(code, message)
        })
        .map(|event| with_correlation(event.clone(), correlation).unwrap_or(event)),
    )?;
    Ok(())
}

fn emit_outcome_json(
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcome: &ReportedOutcome,
    details: &BTreeMap<String, SetDetail>,
    verbose: bool,
) -> Result<(), i32> {
    let set_name = outcome.set.as_str();
    let correlation = format!("update:{set_name}");
    match outcome.status {
        ReportedStatus::Updated => {
            let message = details.get(set_name).map_or_else(
                || format!("updated {set_name}"),
                |detail| detail.message.clone(),
            );
            let built = notice_event(&NoticeEvent {
                related_command: Some("update".to_owned()),
                scope: Some(vec![set_name.to_owned()]),
                ..NoticeEvent::info(NoticeCode::UpdateSetSuccess, message)
            })
            .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event));
            emit_built(out, built)?;
        }
        ReportedStatus::Current | ReportedStatus::Pinned => {
            emit_settled_json(out, outcome.status, set_name, details, &correlation)?;
        }
        ReportedStatus::Unsupported => {
            let message = details.get(set_name).map_or_else(
                || format!("cannot update {set_name}"),
                |detail| detail.message.clone(),
            );
            emit_built(
                out,
                error_event(
                    ErrorCode::UpdateSetUnsupported,
                    &message,
                    None,
                    None,
                    Some("execute"),
                )
                .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event)),
            )?;
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: {}: {message}\n",
                    ErrorCode::UpdateSetUnsupported.name()
                ),
            );
        }
        ReportedStatus::Failed => {
            let message = details.get(set_name).map_or_else(
                || format!("failed to update {set_name}"),
                |detail| detail.message.clone(),
            );
            let code = details
                .get(set_name)
                .and_then(|detail| detail.failure_code)
                .unwrap_or(ErrorCode::UpdateFailed);
            let location = details
                .get(set_name)
                .and_then(|detail| detail.location.as_ref());
            emit_built(
                out,
                located_event(code, &message, location)
                    .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event)),
            )?;
            dx_output::write_stderr(err, format_args!("dx: {}: {message}\n", code.name()));
        }
        ReportedStatus::Blocked => {
            let message = format!("blocked {set_name} (depends on a failed update)");
            emit_built(
                out,
                notice_event(&NoticeEvent {
                    related_command: Some("update".to_owned()),
                    scope: Some(vec![set_name.to_owned()]),
                    ..NoticeEvent::warning(NoticeCode::UpdateSetBlocked, message.clone())
                })
                .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event)),
            )?;
            if verbose && let Err(exit) = check_stdout_write(writeln!(out, "{message}")) {
                return Err(exit);
            }
        }
    }
    Ok(())
}

fn emit_update_json(
    out: &mut dyn Write,
    err: &mut dyn Write,
    report: &UpdateReport,
    details: &BTreeMap<String, SetDetail>,
    verbose: bool,
    recovery: Option<&RecoveryPlan>,
    exit: i32,
) -> Result<(), i32> {
    for outcome in &report.outcomes {
        emit_outcome_json(out, err, outcome, details, verbose)?;
    }
    if let Some(plan) = recovery {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                related_command: Some("update".to_owned()),
                scope: Some(plan.retry_sets.clone()),
                ..NoticeEvent::warning(NoticeCode::UpdateRecovery, plan.message.clone())
            }),
        )?;
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: {}: {}\n",
                NoticeCode::UpdateRecovery.name(),
                plan.message
            ),
        );
    }
    let finished = command_finished(
        exit,
        &FinishedCounts {
            results_complete: Some(true),
            ..FinishedCounts::default()
        },
    );
    emit_event(out, &finished)
}

fn emit_update_text(
    out: &mut dyn Write,
    err: &mut dyn Write,
    report: &UpdateReport,
    details: &BTreeMap<String, SetDetail>,
    verbose: bool,
    recovery: Option<&RecoveryPlan>,
    mode: RunMode,
) -> Result<(), i32> {
    for outcome in &report.outcomes {
        match outcome.status {
            ReportedStatus::Updated | ReportedStatus::Current | ReportedStatus::Pinned => {
                if verbose && let Some(detail) = details.get(outcome.set.as_str()) {
                    let message = &detail.message;
                    check_stdout_write(writeln!(out, "{message}"))?;
                }
            }
            ReportedStatus::Unsupported => {
                if let Some(detail) = details.get(outcome.set.as_str()) {
                    let message = &detail.message;
                    dx_output::write_stderr(
                        err,
                        format_args!(
                            "dx: {}: {message}\n",
                            ErrorCode::UpdateSetUnsupported.name()
                        ),
                    );
                }
            }
            ReportedStatus::Failed => {
                if let Some(detail) = details.get(outcome.set.as_str()) {
                    let code = detail.failure_code.unwrap_or(ErrorCode::UpdateFailed);
                    let message = &detail.message;
                    dx_output::write_stderr(err, format_args!("dx: {}: {message}\n", code.name()));
                }
            }
            ReportedStatus::Blocked => {
                if verbose {
                    check_stdout_write(writeln!(
                        out,
                        "blocked {} (depends on a failed update)",
                        outcome.set
                    ))?;
                }
            }
        }
    }
    if let Some(plan) = recovery {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: {}: {}\n",
                NoticeCode::UpdateRecovery.name(),
                plan.message
            ),
        );
    }
    if verbose {
        check_stdout_write(writeln!(out, "{}", status_summary(report, mode)))?;
    }
    Ok(())
}

fn status_summary(report: &UpdateReport, mode: RunMode) -> String {
    let mut parts = Vec::new();
    for (status, verb) in [
        (ReportedStatus::Updated, "updated"),
        (ReportedStatus::Current, "current"),
        (ReportedStatus::Pinned, "pinned"),
        (ReportedStatus::Unsupported, "unsupported"),
        (ReportedStatus::Failed, "failed"),
        (ReportedStatus::Blocked, "blocked"),
    ] {
        let count = report
            .outcomes
            .iter()
            .filter(|outcome| outcome.status == status)
            .count();
        if count > 0 {
            parts.push(format!("{count} {verb}"));
        }
    }
    format!("{}: {}", mode.command_text(), parts.join(", "))
}
#[cfg(test)]
#[path = "update_check.rs"]
mod update_check;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::{
        CannotStart, Content, ExitZero, GraphRules, HUBS, Hub, LAUNCH_ERRORS, NoBazel, TestEnv,
        UNUSABLE_MANIFESTS, UV,
    };
    use core::sync::atomic::{AtomicBool, Ordering};
    use dx_adopt::dependency_sets::{DependencySet, Ecosystem, RepoHub};
    use dx_exec_core::common::PhaseEffects;
    use dx_plan::args::parse;
    use dx_plan::resolve::QueryResult;
    use dx_process::{BazelHead, ChildStatus, Runner};
    use std::fs;
    #[cfg(unix)]
    use std::fs::Permissions;

    fn workspace(manifest: &str, source: &str) -> (dx_test_scratch::TempDir, Registry) {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        fs::create_dir_all(dir.path().join("web")).unwrap();
        let manifest_path = format!("web/{}", Ecosystem::Npm.manifest_name());
        let lock_path = format!("web/{}", Ecosystem::Npm.lockfiles()[0]);
        fs::write(dir.path().join(&manifest_path), manifest).unwrap();
        fs::write(dir.path().join("web/index.js"), source).unwrap();
        fs::write(
            dir.path().join(&lock_path),
            "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies:\n      left-pad: {specifier: 1.3.0, version: 1.3.0}\n      react: {specifier: 18.0.0, version: 18.0.0}\n\npackages:\n\n  left-pad@1.3.0:\n    resolution: {integrity: sha512-x}\n\n  react@18.0.0:\n    resolution: {integrity: sha512-y}\n\nsnapshots:\n\n  left-pad@1.3.0: {}\n\n  react@18.0.0: {}\n",
        )
        .unwrap();
        let registry = Registry {
            sets: vec![DependencySet {
                name: "npm".to_owned(),
                ecosystem: Ecosystem::Npm,
                manifests: vec![manifest_path],
                locks: vec![lock_path],
                scopes: Vec::new(),
                repository: None,
                unread: None,
                hub: RepoHub::default(),
            }],
        };
        (dir, registry)
    }

    type Case<'input> = (
        &'input str,
        &'input str,
        &'input dyn QueryRunner,
        Generated<'input>,
        (bool, bool),
    );

    const UNUSED_PAD: GraphRules<'_> = GraphRules {
        hub: "",
        rules: &[
            ("//web:bin", &["//web:node_modules/react"]),
            ("//web:node_modules/left-pad", &[]),
            ("//web:node_modules/react", &[]),
        ],
    };

    fn json_invocation(flag: &str) -> Invocation {
        parse(&[
            "update".to_owned(),
            "--apply".to_owned(),
            flag.to_owned(),
            "--output=json".to_owned(),
        ])
        .expect("parse")
    }

    fn assert_runtime_failure(code: i32, expected: i32, out: &[u8], err: &[u8]) {
        let out_owned = String::from_utf8_lossy(out);
        assert_eq!(code, expected, "{out_owned}");
        assert!(
            out_owned.contains("\"code\":\"update_failed\""),
            "{out_owned}"
        );
        assert!(out_owned.contains("command_finished"), "{out_owned}");
        assert!(!String::from_utf8_lossy(err).contains("usage"));
    }

    #[test]
    fn a_failed_add_missing_is_a_runtime_error_on_stdout() {
        let (dir, registry) = workspace(
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
            "import pad from 'left-pad';\nimport React from 'react';\n",
        );
        let fetch =
            |url: &str| -> Result<String, DxError> { Err(DxError::failure(format!("404 {url}"))) };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = add_missing(
            &json_invocation("--add-missing"),
            dir.path(),
            &NoBazel,
            &registry,
            &fetch,
            &mut out,
            &mut err,
        )
        .expect_err("fails");
        assert_runtime_failure(code, dx_error::EXIT_FAILURE, &out, &err);
    }

    #[test]
    fn a_prune_that_cannot_use_a_manifest_exits_by_cause() {
        for (unreadable, expected) in [
            (false, dx_error::EXIT_FAILURE),
            (true, dx_error::EXIT_INFRA),
        ] {
            let (dir, registry) = workspace("{", "");
            if unreadable {
                let manifest = dir.path().join(&registry.sets[0].manifests[0]);
                fs::remove_file(&manifest).unwrap();
                fs::create_dir_all(&manifest).unwrap();
            }
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = prune_unused(
                &json_invocation("--prune"),
                dir.path(),
                &NoBazel,
                &registry,
                &|_| Ok(()),
                &mut out,
                &mut err,
            )
            .expect_err("fails");
            assert_runtime_failure(code, expected, &out, &err);
        }
    }

    #[test]
    fn an_update_that_cannot_use_a_manifest_exits_by_cause() {
        for flags in [&[][..], &["--apply"], &["--apply", "--prune"]] {
            for (name, manifest, expected) in UNUSABLE_MANIFESTS {
                let test = TestEnv::new("unusable-manifest");
                test.cargo_set(&manifest, "version = 4\n");
                let args: Vec<String> = ["update", "--output=json"]
                    .iter()
                    .chain(flags)
                    .map(|&arg| arg.to_owned())
                    .collect();
                let invocation = parse(&args).expect("parse");
                let (mut out, mut err) = (Vec::new(), Vec::new());
                let code = execute_update(&invocation, test.env(&ExitZero, &mut out, &mut err));
                let output = String::from_utf8_lossy(&out);
                assert_runtime_failure(code, expected, &out, &err);
                assert!(
                    output.contains(&format!("\"exit_code\":{expected}")),
                    "{name} {flags:?}: {output}"
                );
            }
        }
    }

    #[test]
    fn a_uv_update_that_cannot_use_a_manifest_exits_by_cause() {
        for flags in [&[][..], &["--apply"], &["--apply", "--prune"]] {
            for (name, manifest, expected) in UNUSABLE_MANIFESTS {
                let test = TestEnv::new("unusable-uv");
                test.hub_set(&UV, &manifest);
                let (code, output) = update_json(&test, &ExitZero, flags);
                assert_eq!(code, expected, "{name} {flags:?}: {output}");
            }
            let test = TestEnv::new("unusable-uv-parent");
            test.uv_set_below_a_directory_manifest();
            let (code, output) = update_json(&test, &ExitZero, flags);
            assert_eq!(code, dx_error::EXIT_INFRA, "parent {flags:?}: {output}");
        }
    }

    fn update_json(test: &TestEnv, runner: &dyn Runner, flags: &[&str]) -> (i32, String) {
        let args = [&["update", "--output=json"], flags].concat();
        let invocation = parse(&dx_testing::cli::strings(&args)).expect("parse");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = execute_update(&invocation, test.env(runner, &mut out, &mut err));
        (code, String::from_utf8_lossy(&out).into_owned())
    }

    struct CannotRefreshRootLock(io::ErrorKind);

    impl Runner for CannotRefreshRootLock {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            _env: &[(&str, &str)],
        ) -> io::Result<ChildStatus> {
            if argv == root_lock::argv(&BazelHead::default()) {
                return Err(io::Error::from(self.0));
            }
            Ok(ChildStatus::exited(0))
        }
    }

    #[test]
    fn an_update_that_cannot_start_a_tool_exits_by_cause() {
        let bazel_only = |hub: &&Hub| !matches!(hub.ecosystem, Ecosystem::Julia | Ecosystem::Uv);
        for (kind, expected) in LAUNCH_ERRORS {
            let runners: [(&str, &dyn Runner); 2] = [
                ("tool", &CannotStart(kind)),
                ("root lock", &CannotRefreshRootLock(kind)),
            ];
            for hub in HUBS.iter().filter(bazel_only) {
                for (name, runner) in runners {
                    let test = TestEnv::new("cannot-start");
                    test.hub_set(hub, &Content::Bytes(b""));
                    dx_test_scratch::write_file(&test.workspace, root_lock::ROOT_LOCK, "{}");
                    let (code, output) = update_json(&test, runner, &["--apply"]);
                    assert_eq!(
                        code, expected,
                        "{name} {:?} {kind:?}: {output}",
                        hub.ecosystem
                    );
                }
            }
        }
    }

    #[test]
    fn an_update_that_cannot_read_a_manifest_exits_3_for_every_hub() {
        for hub in HUBS {
            for flags in [&[][..], &["--apply"], &["--apply", "--prune"]] {
                let test = TestEnv::new("unreadable-manifest");
                test.hub_set(hub, &Content::Directory);
                let (code, output) = update_json(&test, &ExitZero, flags);
                assert_eq!(
                    code,
                    dx_error::EXIT_INFRA,
                    "{:?} {flags:?}: {output}",
                    hub.ecosystem
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_prune_is_a_runtime_error_on_stdout() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, registry) = workspace(
            "{\n  \"dependencies\": {\n    \"left-pad\": \"1.3.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
            "import React from 'react';\n",
        );
        let manifest = dir
            .path()
            .join(format!("web/{}", Ecosystem::Npm.manifest_name()));
        let parent = manifest.parent().expect("manifest dir");
        fs::set_permissions(parent, Permissions::from_mode(0o555)).unwrap();
        dx_test_scratch::obey_permissions();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = prune_unused(
            &json_invocation("--prune"),
            dir.path(),
            &UNUSED_PAD,
            &registry,
            &|_| Ok(()),
            &mut out,
            &mut err,
        )
        .expect_err("fails");
        fs::set_permissions(parent, Permissions::from_mode(0o755)).unwrap();
        assert_runtime_failure(code, dx_error::EXIT_INFRA, &out, &err);
    }

    #[test]
    fn a_manifest_changes_only_when_the_graph_is_complete() {
        const NO_TARGETS: GraphRules<'_> = GraphRules {
            hub: "",
            rules: &[("//web:node_modules/left-pad", &[])],
        };
        let pending = |_: &mut dyn Write| Err(DxError::failure("dx generate has pending changes"));
        let cases: [Case<'_>; 5] = [
            (
                "complete",
                "--prune",
                &UNUSED_PAD,
                &|_| Ok(()),
                (true, true),
            ),
            ("pending", "--prune", &UNUSED_PAD, &pending, (false, false)),
            (
                "no targets",
                "--prune",
                &NO_TARGETS,
                &pending,
                (true, false),
            ),
            ("no graph", "--prune", &NoBazel, &|_| Ok(()), (false, false)),
            (
                "no graph",
                "--add-missing",
                &NoBazel,
                &|_| Ok(()),
                (false, false),
            ),
        ];
        for (name, flag, query, generated, want) in cases {
            let test = TestEnv::new("graph-state");
            test.cargo_set(
                &Content::Bytes(b"[package]\nname = \"x\"\n"),
                "version = 4\n",
            );
            let before = "{\n  \"dependencies\": {\n    \"left-pad\": \"1.3.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n";
            let (dir, mut registry) = workspace(before, "");
            let rust = dependency_sets::load(&test.workspace)
                .expect("sets")
                .expect("cargo set");
            for path in ["MODULE.bazel", "rs/Cargo.toml", "rs/Cargo.lock"] {
                let copied = fs::read_to_string(test.workspace.join(path)).expect(path);
                dx_test_scratch::write_file(dir.path(), path, &copied);
            }
            registry.sets.extend(rust.sets);
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let done = edit_manifests(
                &json_invocation(flag),
                dir.path(),
                query,
                &registry,
                generated,
                &mut out,
                &mut err,
            );
            let manifest = dir.path().join(&registry.sets[0].manifests[0]);
            let changed = fs::read_to_string(manifest).expect("manifest") != before;
            assert_eq!((done.is_ok(), changed), want, "{name} {flag}");
        }
    }

    #[test]
    fn prune_keeps_what_a_used_package_missing_from_the_lock_may_need() {
        const HOOK: &str = "pnpmfileChecksum: sha256-a";
        const ORDER: &str = "ignoredOptionalDependencies: ['!react-dom', '*']";
        const LINKS: &str = "settings: {excludeLinksFromLockfile: true}";
        const REMOVED: &str = "maybe because a pnpmfile hook removes it";
        const EITHER: &str =
            "and it matches both a pattern and a `!` pattern in ignoredOptionalDependencies";
        const LINKED: &str =
            "maybe because pnpm links it to a workspace package and excludeLinksFromLockfile is on";
        const DOM: &str = "//web:node_modules/react-dom";
        const APP: &str = "//app:node_modules/web";
        const APP_STORE: &str = "//:.aspect_rules_js/node_modules/web@0.0.0";
        type Case<'input> = (
            &'input str,
            &'input str,
            &'input str,
            Option<&'input str>,
            &'input [(&'input str, &'input [&'input str])],
        );
        let cases: [Case<'_>; 9] = [
            (
                "dependencies",
                HOOK,
                "a target",
                Some(REMOVED),
                &[("//web:bin", &[DOM])],
            ),
            (
                "dependencies",
                HOOK,
                "a known label",
                Some(REMOVED),
                &[("//web:bin", &[DOM]), (DOM, &[])],
            ),
            (
                "dependencies",
                HOOK,
                "a file inside",
                Some(REMOVED),
                &[("//web:bin", &["//web:node_modules/react-dom/dir"])],
            ),
            (
                "dependencies",
                HOOK,
                "a peer",
                Some(REMOVED),
                &[("//web:bin", &["//web:node_modules/ui"])],
            ),
            (
                "dependencies",
                HOOK,
                "a workspace package",
                Some(REMOVED),
                &[
                    ("//app:bin", &[APP]),
                    (APP, &[APP_STORE]),
                    (APP_STORE, &["//web:pkg"]),
                    ("//web:pkg", &["//web:index.js"]),
                ],
            ),
            (
                "optionalDependencies",
                ORDER,
                "a target",
                Some(EITHER),
                &[("//web:bin", &[DOM])],
            ),
            (
                "dependencies",
                LINKS,
                "a target",
                Some(LINKED),
                &[("//web:bin", &[DOM])],
            ),
            (
                "dependencies",
                HOOK,
                "nothing",
                None,
                &[("//web:bin", &["//web:index.js"])],
            ),
            (
                "optionalDependencies",
                ORDER,
                "nothing",
                None,
                &[("//web:bin", &["//web:index.js"]), (DOM, &[])],
            ),
        ];
        for (section, recorded, user, reason, used) in cases {
            let name = format!("{recorded}, used by {user}");
            let web = format!(
                "{{\n  \"name\": \"web\",\n  \"devDependencies\": {{\n    \"react\": \"18.0.0\",\n    \"ui\": \"1.0.0\"\n  }},\n  \"{section}\": {{\n    \"react-dom\": \"18.0.0\"\n  }}\n}}\n"
            );
            let root = "{\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n";
            let (dir, mut registry) = workspace("{}", "");
            let lock = format!(
                "lockfileVersion: '9.0'\n{recorded}\nimporters:\n  .:\n    dependencies:\n      left-pad: {{specifier: 1.0.0, version: 1.0.0}}\n      react: {{specifier: 18.0.0, version: 18.0.0}}\n  dom: {{}}\n  web:\n    devDependencies:\n      react: {{specifier: 18.0.0, version: 18.0.0}}\n      ui: {{specifier: 1.0.0, version: 1.0.0}}\npackages:\n  left-pad@1.0.0: {{}}\n  react@18.0.0: {{}}\n  ui@1.0.0:\n    peerDependencies: {{react-dom: '*'}}\nsnapshots:\n  left-pad@1.0.0: {{}}\n  react@18.0.0: {{}}\n  ui@1.0.0: {{}}\n"
            );
            let manifests =
                ["", "dom/", "web/"].map(|at| format!("{at}{}", Ecosystem::Npm.manifest_name()));
            let texts = [root, "{\"name\": \"react-dom\"}\n", web.as_str()];
            for (path, text) in manifests.iter().zip(texts) {
                dx_test_scratch::write_file(dir.path(), path, text);
            }
            dx_test_scratch::write_file(dir.path(), "pnpm-lock.yaml", &lock);
            registry.sets[0].manifests = manifests.to_vec();
            registry.sets[0].locks = vec!["pnpm-lock.yaml".to_owned()];
            let mut rules: Vec<(&str, &[&str])> = vec![
                ("//:node_modules/left-pad", &[]),
                ("//:node_modules/react", &[]),
                ("//web:node_modules/react", &[]),
                ("//web:node_modules/ui", &[]),
            ];
            rules.extend(used);
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let done = edit_manifests(
                &json_invocation("--prune"),
                dir.path(),
                &GraphRules {
                    hub: "",
                    rules: &rules,
                },
                &registry,
                &|_| Ok(()),
                &mut out,
                &mut err,
            );
            let errors = String::from_utf8_lossy(&err);
            assert!(done.is_ok(), "{name}: {errors}");
            for (path, before) in manifests.iter().zip(texts) {
                let after = fs::read_to_string(dir.path().join(path)).expect(path);
                let has_react = after.contains("\"react\"");
                let is_kept = before.contains("\"react\"") && reason.is_some();
                assert_eq!(has_react, is_kept, "{name}, {path}: {errors}");
            }
            if let Some(cause) = reason {
                for place in [&manifests[0], &manifests[2]] {
                    let line = format!(
                        "dx: update_unchecked: npm: react (declared in {place}:4): react-dom (declared in {}) may need it, but the lock has no entry for react-dom, {cause}",
                        manifests[2]
                    );
                    assert!(
                        errors.lines().any(|found| found == line),
                        "{name}: {errors}"
                    );
                }
            }
        }
    }

    struct GraphOnce(AtomicBool);

    impl QueryRunner for GraphOnce {
        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            let read = argv.iter().any(|arg| arg == "--output=streamed_jsonproto");
            if read && self.0.swap(true, Ordering::Relaxed) {
                return NoBazel.run_query(argv, cwd);
            }
            UNUSED_PAD.run_query(argv, cwd)
        }
    }

    #[test]
    fn a_failed_addition_undoes_the_prune_before_it() {
        const BEFORE: &str = "{\n  \"dependencies\": {\n    \"left-pad\": \"1.3.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n";
        let test = TestEnv::new("prune-then-add");
        test.cargo_set(
            &Content::Bytes(b"[package]\nname = \"x\"\n"),
            "version = 4\n",
        );
        let (dir, mut registry) = workspace(BEFORE, "");
        let rust = dependency_sets::load(&test.workspace)
            .expect("sets")
            .expect("cargo set");
        for path in ["MODULE.bazel", "rs/Cargo.toml", "rs/Cargo.lock"] {
            let copied = fs::read_to_string(test.workspace.join(path)).expect(path);
            dx_test_scratch::write_file(dir.path(), path, &copied);
        }
        registry.sets.extend(rust.sets);
        let manifest = dir.path().join(&registry.sets[0].manifests[0]);
        let args = [
            "update",
            "--output=json",
            "--apply",
            "--prune",
            "--add-missing",
        ];
        let invocation = parse(&dx_testing::cli::strings(&args)).expect("parse");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = edit_or_restore(
            &invocation,
            dir.path(),
            &GraphOnce(AtomicBool::new(false)),
            &registry,
            &|_| Ok(()),
            &mut out,
            &mut err,
        )
        .map(drop)
        .expect_err("fails");
        let errors = String::from_utf8_lossy(&err);
        assert_eq!(code, dx_error::EXIT_FAILURE, "{errors}");
        assert_eq!(fs::read_to_string(&manifest).expect("manifest"), BEFORE);
        assert!(errors.contains("update_pruned"), "{errors}");
        assert!(errors.contains("update_restored"), "{errors}");
        assert!(!errors.contains("no manifest was changed"), "{errors}");
    }

    #[test]
    fn only_pending_changes_ask_for_a_generate() {
        for (code, kind, want) in [
            (dx_error::EXIT_SUCCESS, PhaseKind::Clean, None),
            (
                dx_error::EXIT_FAILURE,
                PhaseKind::Findings,
                Some((ErrorKind::Failure, "pending changes")),
            ),
            (
                dx_error::EXIT_FAILURE,
                PhaseKind::GenerateFailed,
                Some((ErrorKind::Failure, "dx generate failed")),
            ),
            (
                dx_error::EXIT_INFRA,
                PhaseKind::Host,
                Some((ErrorKind::Infra, "dx generate failed")),
            ),
        ] {
            let run = PhaseRun {
                code,
                effects: PhaseEffects::default(),
                kind,
            };
            let error = generated_state(run).err();
            assert_eq!(
                error.as_ref().map(DxError::kind),
                want.map(|(cause, _)| cause)
            );
            if let (Some(error), Some((_, text))) = (error, want) {
                assert!(error.message().contains(text), "{error}");
            }
        }
    }
}
