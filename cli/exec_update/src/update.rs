#[path = "update_consumer.rs"]
mod update_consumer;
use super::{update_add_missing, update_outdated, update_prune, update_unused};
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Registry;
use dx_exec_core::common::{
    CODE_UPDATE_FAILED, CODE_UPDATE_SET_BLOCKED, CODE_UPDATE_SET_CURRENT, CODE_UPDATE_SET_PINNED,
    CODE_UPDATE_SET_SUCCESS, Env, check_stdout_write, emit_built, emit_event, pre_exec,
    report_dx_error,
};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, error_event, notice_event,
    with_correlation,
};
use dx_plan::args::{Command, Invocation};
use dx_plan::reports::plan_reports;
use dx_plan::resolve::QueryRunner;
use dx_plan::slots::Phase;
use dx_plan::slots::Stop;
use dx_process::root_lock;
use dx_update::backend;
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
use std::io;
use std::io::Write;

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunMode {
    Check,
    Update,
}

impl RunMode {
    fn command_text(self) -> &'static str {
        match self {
            Self::Update | Self::Check => "dx update",
        }
    }

    fn mode_text(self) -> &'static str {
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

    fn retry_mode(self) -> RetryMode {
        match self {
            Self::Update => RetryMode::Apply,
            Self::Check => RetryMode::Check,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Check => "check",
        }
    }
}

struct FinishUpdate<'input> {
    attempted: Vec<SetOutcome>,
    details: BTreeMap<String, SetDetail>,
    err: &'input mut dyn Write,
    invocation: &'input Invocation,
    locks: BTreeMap<String, Vec<String>>,
    mode: RunMode,
    out: &'input mut dyn Write,
    refresh_failure: Option<String>,
    selected: Vec<String>,
    verbose: bool,
}

pub(super) struct SetDetail {
    failure_code: Option<&'static str>,
    message: String,
}

type Status = (SetStatus, String);

struct SlotGate<'input> {
    busy: Option<String>,
    err: &'input mut dyn Write,
    events: &'input mut dyn Write,
    phase: Phase,
}

impl SlotGate<'_> {
    fn before(&mut self, argv: &[String]) -> Result<(), i32> {
        let taken = self
            .phase
            .need(backend::runs_bazel(argv), &mut *self.err, &mut *self.events);
        match taken {
            Ok(_) => Ok(()),
            Err(Stop::Signal(signo)) => Err(signo),
            Err(Stop::Busy(holder)) => {
                self.busy = Some(holder);
                Err(1)
            }
        }
    }
}

pub(crate) fn execute_update(invocation: &Invocation, env: Env<'_>) -> i32 {
    debug_assert!(
        invocation.command == Command::Update,
        "update dispatch guards commands"
    );
    match plan_reports(
        env.workspace,
        invocation.command,
        &invocation.reports,
        &invocation.output,
    ) {
        Ok(_) => {}
        Err(error) => return pre_exec(invocation.output, env.out, env.err, &error.to_string()),
    }
    let verbose = invocation.chatty();
    let mode = RunMode::of(invocation);
    if let Some(registry) = match dependency_sets::load(env.workspace) {
        Ok(registry) => registry,
        Err(error) => return pre_exec(invocation.output, env.out, env.err, &error.to_string()),
    } {
        if invocation.prune
            && let Err(code) = prune_unused(
                invocation,
                env.workspace,
                env.query_runner,
                &registry,
                env.out,
                env.err,
            )
        {
            return code;
        }
        let fetch = update_outdated::registry_fetch();
        if invocation.add_missing
            && let Err(code) = add_missing(
                invocation,
                env.workspace,
                env.query_runner,
                &registry,
                fetch.as_ref(),
                env.out,
                env.err,
            )
        {
            return code;
        }
        if invocation.applies()
            && !invocation.offline
            && !invocation.frozen
            && let Err(code) = add_named(
                invocation,
                env.workspace,
                &registry,
                fetch.as_ref(),
                env.out,
                env.err,
            )
        {
            return code;
        }
        return update_consumer::execute_configured(invocation, env, &registry, verbose, mode);
    }
    let message = no_sets_message(env.workspace);
    pre_exec(invocation.output, env.out, env.err, &message)
}

pub(super) fn no_sets_message(workspace: &Path) -> String {
    let unlocked = match dx_adopt::unlocked_manifests(workspace) {
        Ok(unlocked) => unlocked,
        Err(error) => return format!("lock hubs not read: {error}"),
    };
    if unlocked.is_empty() {
        "no dependency sets".to_owned()
    } else {
        format!(
            "no lock yet for {}; run dx generate --apply",
            unlocked.join(", ")
        )
    }
}

fn prune_unused(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    registry: &Registry,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    let resolved = match dependency_sets::resolve(registry, &invocation.targets) {
        Ok(resolved) => resolved,
        Err(error) => return Err(pre_exec(invocation.output, out, err, &error.to_string())),
    };
    let unused = match update_unused::find(
        workspace,
        &resolved,
        query_runner,
        &invocation.bazel_startup_options,
    ) {
        Ok(unused) => unused,
        Err(error) => return Err(pre_exec(invocation.output, out, err, &error.to_string())),
    };
    match update_prune::prune(workspace, &unused) {
        Ok(removed) => {
            for item in removed {
                dx_output::write_stderr(
                    err,
                    format_args!(
                        "dx: update_pruned: {}: {} (removed from {}:{})\n",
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
            CODE_UPDATE_FAILED,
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
        Err(error) => return Err(pre_exec(invocation.output, out, err, &error.to_string())),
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
        Err(error) => return Err(pre_exec(invocation.output, out, err, &error.to_string())),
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
    added: Result<Vec<update_add_missing::Added>, dx_error::DxError>,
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
            CODE_UPDATE_FAILED,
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
        locks,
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
                CODE_UPDATE_FAILED,
                &dx_error::DxError::failure(error.to_string()),
            );
        }
    };
    let recovery = recovery::plan(&report, mode.retry_mode(), &locks);
    if let Some(message) = refresh_failure {
        let set = root_lock::ROOT_LOCK.to_owned();
        report.outcomes.push(ReportedOutcome {
            set: set.clone(),
            status: ReportedStatus::Failed,
        });
        report.overall_failure = true;
        let _unused1 = details.insert(
            set,
            SetDetail {
                message,
                failure_code: None,
            },
        );
    }
    if invocation.output == OutputMode::Json {
        emit_update_json(out, err, &report, &details, verbose, recovery.as_ref())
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
    }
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
    }
}

fn unavailable_message(name: &str) -> String {
    format!(
        "cannot check {name}: no check tool is set up for it; refresh with `dx update --apply {name}`"
    )
}

fn backend_error_status(error: &BackendError, verb: &str, name: &str) -> Status {
    match *error {
        BackendError::Unsupported { set: _, reason: _ } => (
            SetStatus::Unsupported,
            format!("cannot {verb} {name}: {error}"),
        ),
        BackendError::OfflineRequired { set: _ }
        | BackendError::FrozenLocked { set: _ }
        | BackendError::NonUtf8Path { set: _, path: _ }
        | BackendError::BackendUnavailable {
            set: _,
            tool: _,
            var: _,
            what: _,
            detail: _,
        }
        | BackendError::NoCacheDir { set: _, tool: _ }
        | BackendError::Hubs { detail: _ } => (
            SetStatus::Failed,
            format!("failed to {verb} {name}: {error}"),
        ),
    }
}

fn runner_status(
    launched: io::Result<dx_process::ChildStatus>,
    verb: &str,
    name: &str,
    ok: Status,
) -> Status {
    match launched {
        Err(error) => (
            SetStatus::Failed,
            format!("failed to {verb} {name}: failed to launch updater: {error}"),
        ),
        Ok(status) => match status.code {
            Some(0) => ok,
            Some(code) => (
                SetStatus::Failed,
                format!("failed to {verb} {name}: updater exited {code}"),
            ),
            None => (
                SetStatus::Failed,
                format!("failed to {verb} {name}: updater terminated by signal"),
            ),
        },
    }
}

fn emit_settled_json(
    out: &mut dyn Write,
    status: &ReportedStatus,
    set_name: &str,
    details: &BTreeMap<String, SetDetail>,
    correlation: &str,
) -> Result<(), i32> {
    let (code, fallback) = match *status {
        ReportedStatus::Current => (
            CODE_UPDATE_SET_CURRENT,
            format!("{set_name} lockfile current"),
        ),
        ReportedStatus::Updated
        | ReportedStatus::Pinned
        | ReportedStatus::Unsupported
        | ReportedStatus::Failed
        | ReportedStatus::Blocked => (
            CODE_UPDATE_SET_PINNED,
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
                ..NoticeEvent::info(CODE_UPDATE_SET_SUCCESS, message)
            })
            .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event));
            emit_built(out, built)?;
        }
        ReportedStatus::Current | ReportedStatus::Pinned => {
            emit_settled_json(out, &outcome.status, set_name, details, &correlation)?;
        }
        ReportedStatus::Unsupported => {
            let message = details.get(set_name).map_or_else(
                || format!("cannot update {set_name}"),
                |detail| detail.message.clone(),
            );
            emit_built(
                out,
                error_event(
                    "update_set_unsupported",
                    &message,
                    None,
                    None,
                    Some("execute"),
                )
                .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event)),
            )?;
            dx_output::write_stderr(err, format_args!("dx: update_set_unsupported: {message}\n"));
        }
        ReportedStatus::Failed => {
            let message = details.get(set_name).map_or_else(
                || format!("failed to update {set_name}"),
                |detail| detail.message.clone(),
            );
            let code = details
                .get(set_name)
                .and_then(|detail| detail.failure_code)
                .unwrap_or(CODE_UPDATE_FAILED);
            emit_built(
                out,
                error_event(code, &message, None, None, Some("execute"))
                    .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event)),
            )?;
            dx_output::write_stderr(err, format_args!("dx: {code}: {message}\n"));
        }
        ReportedStatus::Blocked => {
            let message = format!("blocked {set_name} (depends on a failed update)");
            emit_built(
                out,
                notice_event(&NoticeEvent {
                    related_command: Some("update".to_owned()),
                    scope: Some(vec![set_name.to_owned()]),
                    ..NoticeEvent::warning(CODE_UPDATE_SET_BLOCKED, message.clone())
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
) -> i32 {
    let exit = report::exit_code(report);
    for outcome in &report.outcomes {
        if let Err(exit_5) = emit_outcome_json(out, err, outcome, details, verbose) {
            return exit_5;
        }
    }
    if let Some(plan) = recovery {
        if let Err(exit_4) = emit_built(
            out,
            notice_event(&NoticeEvent {
                related_command: Some("update".to_owned()),
                scope: Some(plan.retry_sets.clone()),
                ..NoticeEvent::warning(recovery::RECOVERY_CODE, plan.message.clone())
            }),
        ) {
            return exit_4;
        }
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {}\n", recovery::RECOVERY_CODE, plan.message),
        );
    }
    let finished = command_finished(
        exit,
        &FinishedCounts {
            results_complete: Some(true),
            ..FinishedCounts::default()
        },
    );
    if let Err(exit_3) = emit_event(out, &finished) {
        return exit_3;
    }
    exit
}

fn emit_update_text(
    out: &mut dyn Write,
    err: &mut dyn Write,
    report: &UpdateReport,
    details: &BTreeMap<String, SetDetail>,
    verbose: bool,
    recovery: Option<&RecoveryPlan>,
    mode: RunMode,
) -> i32 {
    let exit = report::exit_code(report);
    for outcome in &report.outcomes {
        match outcome.status {
            ReportedStatus::Updated | ReportedStatus::Current | ReportedStatus::Pinned => {
                if verbose && let Some(detail) = details.get(outcome.set.as_str()) {
                    let message = &detail.message;
                    if let Err(exit_2) = check_stdout_write(writeln!(out, "{message}")) {
                        return exit_2;
                    }
                }
            }
            ReportedStatus::Unsupported => {
                if let Some(detail) = details.get(outcome.set.as_str()) {
                    let message = &detail.message;
                    dx_output::write_stderr(
                        err,
                        format_args!("dx: update_set_unsupported: {message}\n"),
                    );
                }
            }
            ReportedStatus::Failed => {
                if let Some(detail) = details.get(outcome.set.as_str()) {
                    let code = detail.failure_code.unwrap_or(CODE_UPDATE_FAILED);
                    let message = &detail.message;
                    dx_output::write_stderr(err, format_args!("dx: {code}: {message}\n"));
                }
            }
            ReportedStatus::Blocked => {
                if verbose
                    && let Err(exit_inner) = check_stdout_write(writeln!(
                        out,
                        "blocked {} (depends on a failed update)",
                        outcome.set
                    ))
                {
                    return exit_inner;
                }
            }
        }
    }
    if let Some(plan) = recovery {
        dx_output::write_stderr(
            err,
            format_args!("dx: {}: {}\n", recovery::RECOVERY_CODE, plan.message),
        );
    }
    if verbose
        && let Err(exit_next) =
            check_stdout_write(writeln!(out, "{}", status_summary(report, mode)))
    {
        return exit_next;
    }
    exit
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
    use dx_adopt::dependency_sets::{DependencySet, Ecosystem, Registry};
    use dx_error::DxError;
    use dx_plan::args::parse;
    use dx_plan::resolve::QueryResult;
    use dx_plan::resolve::QueryRunner;
    use std::fs;
    use std::fs::Permissions;
    use std::io;
    use std::path::Path;

    struct NoQuery;

    impl QueryRunner for NoQuery {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Err(io::Error::other("no bazel"))
        }
    }

    fn workspace(manifest: &str, source: &str) -> (tempfile::TempDir, Registry) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("web")).unwrap();
        let manifest_path = format!("web/{}", Ecosystem::Npm.manifest_name());
        let lock_path = format!("web/{}", Ecosystem::Npm.lockfiles()[0]);
        fs::write(dir.path().join(&manifest_path), manifest).unwrap();
        fs::write(dir.path().join("web/index.js"), source).unwrap();
        fs::write(
            dir.path().join(&lock_path),
            "lockfileVersion: '9.0'\n\npackages:\n\n  left-pad@1.3.0:\n    resolution: {integrity: sha512-x}\n\n  react@18.0.0:\n    resolution: {integrity: sha512-y}\n",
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
            }],
        };
        (dir, registry)
    }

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
            &NoQuery,
            &registry,
            &fetch,
            &mut out,
            &mut err,
        )
        .expect_err("fails");
        assert_runtime_failure(code, dx_error::EXIT_FAILURE, &out, &err);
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
        if fs::write(parent.join("probe"), b"").is_ok() {
            return;
        }
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = prune_unused(
            &json_invocation("--prune"),
            dir.path(),
            &NoQuery,
            &registry,
            &mut out,
            &mut err,
        )
        .expect_err("fails");
        fs::set_permissions(parent, Permissions::from_mode(0o755)).unwrap();
        assert_runtime_failure(code, dx_error::EXIT_INFRA, &out, &err);
    }
}
