use dx_error::DxError;
use dx_exec_core::common::{
    CODE_FROZEN_LOCKED, CODE_OFFLINE_REQUIRED, CODE_UPDATE_FAILED, CODE_UPDATE_SET_SUCCESS,
    check_stdout_write, emit_built, emit_event, operational, pre_exec,
};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, error_event, notice_event,
};
use dx_plan::args::Invocation;

pub(crate) struct EditVerb {
    pub(crate) command: &'static str,
    pub(crate) noun: &'static str,
    pub(crate) notice_code: &'static str,
    pub(crate) failure_code: &'static str,
    pub(crate) noop_note: &'static str,
}

pub(crate) struct DepEdit<'a> {
    pub(crate) verb: &'a EditVerb,
    pub(crate) target: &'a dx_update::edit::DepTarget,
    pub(crate) selector: &'a str,
    pub(crate) edited: String,
    pub(crate) kept: String,
}

pub(crate) struct ConfiguredTarget {
    pub(crate) name: String,
    pub(crate) manifests: Vec<String>,
    pub(crate) kind: dx_update::edit::ConfiguredKind,
    pub(crate) repository: Option<String>,
}

pub(crate) fn unknown_set_error(workspace: &std::path::Path, head: &str) -> String {
    let mut names: Vec<String> = match dx_adopt::dependency_sets::load(workspace) {
        Ok(Some(registry)) => registry.names().into_iter().map(String::from).collect(),
        _ => Vec::new(),
    };
    names.sort();
    names.extend(
        dx_update::edit::UpdateSet::builtin_names()
            .into_iter()
            .map(String::from),
    );
    format!(
        "unknown dependency set \"{head}\"; expected {}",
        names.join(", ")
    )
}

fn configured_kind(
    ecosystem: dx_adopt::dependency_sets::Ecosystem,
    foreign: bool,
) -> Option<dx_update::edit::ConfiguredKind> {
    match ecosystem {
        dx_adopt::dependency_sets::Ecosystem::Bazel => Some(dx_update::edit::ConfiguredKind::Bazel),
        dx_adopt::dependency_sets::Ecosystem::Uv if foreign => {
            Some(dx_update::edit::ConfiguredKind::Uv)
        }
        dx_adopt::dependency_sets::Ecosystem::Npm if foreign => {
            Some(dx_update::edit::ConfiguredKind::Npm)
        }
        dx_adopt::dependency_sets::Ecosystem::Cargo if foreign => {
            Some(dx_update::edit::ConfiguredKind::Cargo)
        }
        dx_adopt::dependency_sets::Ecosystem::Maven if foreign => {
            Some(dx_update::edit::ConfiguredKind::Maven)
        }
        dx_adopt::dependency_sets::Ecosystem::Nuget if foreign => {
            Some(dx_update::edit::ConfiguredKind::Nuget)
        }
        dx_adopt::dependency_sets::Ecosystem::Go if foreign => {
            Some(dx_update::edit::ConfiguredKind::Go)
        }
        dx_adopt::dependency_sets::Ecosystem::Ruby if foreign => {
            Some(dx_update::edit::ConfiguredKind::Ruby)
        }
        dx_adopt::dependency_sets::Ecosystem::Cpan if foreign => {
            Some(dx_update::edit::ConfiguredKind::Cpan)
        }
        dx_adopt::dependency_sets::Ecosystem::Pub if foreign => {
            Some(dx_update::edit::ConfiguredKind::Pub)
        }
        dx_adopt::dependency_sets::Ecosystem::Julia if foreign => {
            Some(dx_update::edit::ConfiguredKind::Julia)
        }
        dx_adopt::dependency_sets::Ecosystem::Composer if foreign => {
            Some(dx_update::edit::ConfiguredKind::Composer)
        }
        dx_adopt::dependency_sets::Ecosystem::Cabal if foreign => {
            Some(dx_update::edit::ConfiguredKind::Cabal)
        }
        dx_adopt::dependency_sets::Ecosystem::SwiftPm if foreign => {
            Some(dx_update::edit::ConfiguredKind::SwiftPm)
        }
        dx_adopt::dependency_sets::Ecosystem::Opam if foreign => {
            Some(dx_update::edit::ConfiguredKind::Opam)
        }
        dx_adopt::dependency_sets::Ecosystem::Hex if foreign => {
            Some(dx_update::edit::ConfiguredKind::Hex)
        }
        dx_adopt::dependency_sets::Ecosystem::Uv
        | dx_adopt::dependency_sets::Ecosystem::Npm
        | dx_adopt::dependency_sets::Ecosystem::Ruby
        | dx_adopt::dependency_sets::Ecosystem::PowerShell
        | dx_adopt::dependency_sets::Ecosystem::Cargo
        | dx_adopt::dependency_sets::Ecosystem::Maven
        | dx_adopt::dependency_sets::Ecosystem::Nuget
        | dx_adopt::dependency_sets::Ecosystem::Go
        | dx_adopt::dependency_sets::Ecosystem::Cpan
        | dx_adopt::dependency_sets::Ecosystem::Pub
        | dx_adopt::dependency_sets::Ecosystem::Julia
        | dx_adopt::dependency_sets::Ecosystem::Hex
        | dx_adopt::dependency_sets::Ecosystem::Composer
        | dx_adopt::dependency_sets::Ecosystem::Dub
        | dx_adopt::dependency_sets::Ecosystem::Fpm
        | dx_adopt::dependency_sets::Ecosystem::Zig
        | dx_adopt::dependency_sets::Ecosystem::LuaRocks
        | dx_adopt::dependency_sets::Ecosystem::Opam
        | dx_adopt::dependency_sets::Ecosystem::SwiftPm
        | dx_adopt::dependency_sets::Ecosystem::Cabal
        | dx_adopt::dependency_sets::Ecosystem::Ansible
        | dx_adopt::dependency_sets::Ecosystem::Bicep => None,
    }
}

pub(crate) fn configured_set(
    verb: &EditVerb,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
    workspace: &std::path::Path,
    foreign: bool,
) -> Result<Option<ConfiguredTarget>, i32> {
    let registry = match dx_adopt::dependency_sets::load(workspace) {
        Ok(Some(registry)) => registry,
        Ok(None) => return Ok(None),
        Err(error) => return Err(pre_exec(invocation.output, out, err, &error.to_string())),
    };
    let Some(selector) = invocation.targets.first() else {
        return Ok(None);
    };
    let head = selector
        .split_once(':')
        .map_or(selector.as_str(), |(head, _)| head);
    let Some(set) = registry.find(head) else {
        return Ok(None);
    };
    let kind = configured_kind(set.ecosystem, foreign);
    match (set.ecosystem, kind) {
        (_, Some(kind)) => {
            let cabal_manifests;
            let manifests = if kind == dx_update::edit::ConfiguredKind::Cabal {
                cabal_manifests =
                    dx_update::discover::cabal::cabal_files(workspace, &set.manifests);
                &cabal_manifests
            } else {
                &set.manifests
            };
            let arity_ok = if kind == dx_update::edit::ConfiguredKind::Cargo {
                !manifests.is_empty()
            } else {
                manifests.len() == 1
            };
            if !arity_ok {
                return Err(operational(
                    invocation,
                    out,
                    err,
                    verb.failure_code,
                    &format!(
                        "{} needs {} in set {}",
                        verb.command,
                        manifest_need(set.ecosystem, kind),
                        set.name
                    ),
                ));
            }
            Ok(Some(ConfiguredTarget {
                name: set.name.clone(),
                manifests: manifests.clone(),
                kind,
                repository: set.repository.clone(),
            }))
        }
        (_, None) => Err(operational(
            invocation,
            out,
            err,
            verb.failure_code,
            &format!(
                "{} is not supported for ecosystem {} set {} (supported operations: {})",
                verb.command,
                set.ecosystem.name(),
                set.name,
                set.ecosystem.supported_operations(),
            ),
        )),
    }
}

pub(crate) fn preflight(
    verb: &EditVerb,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
    workspace: &std::path::Path,
    target: &dx_update::edit::DepTarget,
    selector: &str,
) -> Result<(), i32> {
    if invocation.frozen {
        return Err(operational(
            invocation,
            out,
            err,
            CODE_FROZEN_LOCKED,
            &format!(
                "frozen_locked: cannot {} {selector} while frozen: frozen forbids manifest and lock resolution changes (no manifest changes performed)",
                verb.noun,
            ),
        ));
    }
    if invocation.offline
        && target.needs_update_refresh()
        && let Some((_, Err(dx_update::backend::BackendError::OfflineRequired { set: _ }))) =
            refresh_plan(workspace, invocation, target, None)
    {
        return Err(operational(
            invocation,
            out,
            err,
            CODE_OFFLINE_REQUIRED,
            &format!(
                "cannot refresh {selector} without network: re-run without --offline once connected (no {} performed)",
                verb.noun,
            ),
        ));
    }
    if target.needs_update_refresh() && target.configured.is_none() {
        return Err(operational(
            invocation,
            out,
            err,
            verb.failure_code,
            &format!(
                "cannot refresh {selector}: no dependency set in MODULE.bazel owns it (no {} performed)",
                verb.noun
            ),
        ));
    }
    if let Some(refusal) = hub_gate_refusal(workspace, target) {
        return Err(operational(
            invocation,
            out,
            err,
            verb.failure_code,
            &format!(
                "cannot refresh {selector}: {refusal} (no {} performed)",
                verb.noun
            ),
        ));
    }
    if (target.is_configured_bazel()
        || matches!(&target.configured, Some(set) if matches!(
            set.kind,
            dx_update::edit::ConfiguredKind::Cargo
                | dx_update::edit::ConfiguredKind::Maven
                | dx_update::edit::ConfiguredKind::Go
        )))
        && let Some((_, Err(dx_update::backend::BackendError::Unsupported { reason, set: _ }))) =
            refresh_plan(workspace, invocation, target, None)
    {
        return Err(operational(
            invocation,
            out,
            err,
            verb.failure_code,
            &format!(
                "cannot refresh {selector}: {reason} (no {} performed)",
                verb.noun,
            ),
        ));
    }
    Ok(())
}

fn hub_gate_refusal(
    workspace: &std::path::Path,
    target: &dx_update::edit::DepTarget,
) -> Option<String> {
    let configured = target.configured.as_ref()?;
    if !matches!(
        configured.kind,
        dx_update::edit::ConfiguredKind::Cargo
            | dx_update::edit::ConfiguredKind::Maven
            | dx_update::edit::ConfiguredKind::Go
    ) {
        return None;
    }
    let registry = dx_adopt::dependency_sets::load(workspace).ok()??;
    let set = registry.find(&configured.name)?;
    let set = dx_adopt::dependency_sets::ResolvedSet::of(set);
    if let Err(error) = dx_adopt::dependency_sets::check_files(workspace, &set, false) {
        return Some(error.to_string());
    }
    if let Err(error) = dx_adopt::dependency_sets::check_backend_settings(workspace, &set) {
        return Some(error.to_string());
    }
    dx_update::backend::host_env_refusal(&set, false, &|key| std::env::var_os(key).is_some())
        .map(|error| error.to_string())
}

pub(crate) struct EditIo<'a> {
    pub(crate) workspace: &'a std::path::Path,
    pub(crate) runner: &'a dyn dx_process::Runner,
    pub(crate) query_runner: &'a dyn dx_plan::resolve::QueryRunner,
    pub(crate) out: &'a mut dyn std::io::Write,
    pub(crate) err: &'a mut dyn std::io::Write,
}

pub(crate) fn write_and_refresh(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    io: EditIo<'_>,
    planned: &[(String, String)],
    verbose: bool,
) -> i32 {
    let EditIo {
        workspace,
        runner,
        query_runner,
        out,
        err,
    } = io;
    let verb = edit.verb;
    let request = edit.target;
    for (manifest, text) in planned {
        let written = dx_path::workspace::resolve_target_in_workspace(workspace, manifest)
            .and_then(|target| dx_atomic_fs::write_atomic(&target, text.as_bytes()));
        if written.is_err() {
            return operational(
                invocation,
                out,
                err,
                verb.failure_code,
                &format!(
                    "failed to {} {}: cannot write {manifest}",
                    verb.noun, edit.selector
                ),
            );
        }
    }
    if request.set == dx_update::edit::UpdateSet::Pins
        && let Err(error) = regenerate_pins_data(runner, workspace, &invocation.bazel_head())
    {
        return operational(
            invocation,
            out,
            err,
            verb.failure_code,
            &format!(
                "failed to {} {}: {error} ({})",
                verb.noun, edit.selector, edit.kept
            ),
        );
    }
    let manifest = planned
        .iter()
        .map(|(manifest, _)| manifest.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let manifest = manifest.as_str();
    if !request.needs_update_refresh() {
        return report_edit_only(edit, invocation, out, err, manifest, verbose);
    }
    let Some((update_name, planned_refresh)) =
        refresh_plan(workspace, invocation, request, Some((runner, query_runner)))
    else {
        return operational(
            invocation,
            out,
            err,
            verb.failure_code,
            &format!(
                "failed to refresh {}: no refresh for file-only set",
                edit.selector
            ),
        );
    };
    let plan = match planned_refresh {
        Ok(plan) => plan,
        Err(error) => {
            return report_plan_failure(edit, invocation, out, err, manifest, &update_name, error);
        }
    };
    let io = EditIo {
        workspace,
        runner,
        query_runner,
        out,
        err,
    };
    run_refresh(edit, invocation, io, manifest, &update_name, plan, verbose)
}

fn regenerate_pins_data(
    runner: &dyn dx_process::Runner,
    workspace: &std::path::Path,
    head: &dx_process::BazelHead,
) -> Result<(), DxError> {
    if !workspace.join(dx_update::pins::DATA_FILE).is_file() {
        return Ok(());
    }
    let target = dx_update::pins::DATA_TARGET;
    let mut argv = head.argv("run");
    argv.push(target.to_owned());
    let status = runner
        .run(&argv, workspace, &[])
        .map_err(|error| DxError::from_io(format!("cannot run {target}"), &error))?;
    match status.code {
        Some(0) => Ok(()),
        Some(code) => Err(DxError::failure(format!("{target} exited {code}"))),
        None => Err(DxError::failure(format!("{target} terminated by signal"))),
    }
}

fn report_edit_only(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
    manifest: &str,
    verbose: bool,
) -> i32 {
    let request = edit.target;
    let verb = edit.verb;
    let message = match request.follow_up() {
        Err(error) => {
            return operational(invocation, out, err, verb.failure_code, &error.to_string());
        }
        Ok(Some(follow_up)) => format!("{} ({follow_up})", edit.edited),
        Ok(None) => format!(
            "{} (then run preset flag-diff review plus `bazel build //...`)",
            edit.edited
        ),
    };
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_built(out, notice_event(&edited_notice(edit, manifest, &message))) {
            return exit;
        }
        let finished = command_finished(
            0,
            &FinishedCounts {
                results_complete: Some(true),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return exit;
        }
        return 0;
    }
    if verbose && let Err(exit) = check_stdout_write(writeln!(out, "{message}")) {
        return exit;
    }
    0
}

fn report_plan_failure(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
    manifest: &str,
    update_name: &str,
    error: dx_update::backend::BackendError,
) -> i32 {
    match error {
        dx_update::backend::BackendError::Unsupported { reason, set: _ } => refresh_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            &DxError::failure(format!("unsupported refresh: {reason}")),
        ),
        dx_update::backend::BackendError::OfflineRequired { set: _ } => backend_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            dx_update::backend::BackendError::OfflineRequired {
                set: update_name.to_owned(),
            },
        ),
        dx_update::backend::BackendError::FrozenLocked { set: _ } => backend_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            dx_update::backend::BackendError::FrozenLocked {
                set: update_name.to_owned(),
            },
        ),
        unavailable @ (dx_update::backend::BackendError::BackendUnavailable {
            set: _,
            tool: _,
            var: _,
            what: _,
            detail: _,
        }
        | dx_update::backend::BackendError::NoCacheDir { set: _, tool: _ }
        | dx_update::backend::BackendError::NonUtf8Path { set: _, path: _ }
        | dx_update::backend::BackendError::Hubs { detail: _ }) => refresh_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            &DxError::failure(unavailable.to_string()),
        ),
    }
}

fn run_refresh(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    io: EditIo<'_>,
    manifest: &str,
    update_name: &str,
    plan: RefreshPlan,
    verbose: bool,
) -> i32 {
    let EditIo {
        workspace,
        runner,
        out,
        err,
        query_runner: _,
    } = io;
    let verb = edit.verb;
    let request = edit.target;
    let update_selector = request.refresh_selector();
    let refresh_command = request.refresh_command();
    let refreshed = |note: &str| {
        format!(
            "{} and refreshed {update_selector} via `{refresh_command}` automatically ({note})",
            edit.edited
        )
    };
    let kept = &edit.kept;
    let mut finish = |result: Result<(), DxError>, message: String| match result {
        Ok(()) => emit_refreshed(
            edit,
            invocation,
            out,
            manifest,
            &message,
            update_name,
            verbose,
        )
        .err()
        .unwrap_or(0),
        Err(failure) => refresh_failed(edit, invocation, out, err, manifest, &failure),
    };
    match plan {
        RefreshPlan::Backend(dx_update::backend::BackendPlan::Noop) => {
            finish(Ok(()), refreshed(verb.noop_note))
        }
        RefreshPlan::Backend(dx_update::backend::BackendPlan::Staged(run)) => {
            let result = refresh_staged(
                &run,
                runner,
                workspace,
                update_name,
                &update_selector,
                request.target_manifest(),
                kept,
            );
            finish(result, refreshed("go lock regenerated"))
        }
        RefreshPlan::Backend(dx_update::backend::BackendPlan::Run { argv, env }) => {
            let result = launch_refresh(
                runner,
                &argv,
                &env,
                workspace,
                &update_selector,
                "updater",
                kept,
            );
            finish(result, refreshed("resolver-owned"))
        }
        RefreshPlan::Backend(dx_update::backend::BackendPlan::Sequence(runs)) => {
            let result = runs.iter().try_for_each(|run| {
                launch_refresh(
                    runner,
                    &run.argv,
                    &run.env,
                    workspace,
                    &update_selector,
                    "updater",
                    kept,
                )
            });
            finish(result, refreshed("resolver-owned"))
        }
        RefreshPlan::InDir(run) => {
            let lock = in_dir_lock(request, &run.dir);
            let result = launch_refresh(
                runner,
                &run.argv,
                &run.env,
                &workspace.join(&run.dir),
                &lock,
                &format!("`{refresh_command}` in {}", run.dir),
                kept,
            )
            .and_then(|()| {
                if !request.is_configured_bazel() {
                    return Ok(());
                }
                dx_adopt::module_lock::check_general_only(&workspace.join(&lock)).map_err(|error| {
                    match error {
                        dx_adopt::module_lock::LockCheckError::Unreadable(message) => {
                            DxError::infra(format!("{message} ({kept})"))
                        }
                        dx_adopt::module_lock::LockCheckError::Invalid(message) => {
                            DxError::failure(format!("{message} ({kept})"))
                        }
                    }
                })
            });
            let message = format!(
                "{} and refreshed {lock} via `{refresh_command}`",
                edit.edited
            );
            finish(result, message)
        }
    }
}

fn in_dir_lock(request: &dx_update::edit::DepTarget, dir: &str) -> String {
    let lock_name = if request.is_configured_ruby() {
        dx_adopt::dependency_sets::Ecosystem::Ruby
            .lockfiles()
            .first()
            .map_or("", String::as_str)
    } else {
        "MODULE.bazel.lock"
    };
    match dir {
        "." => lock_name.to_owned(),
        dir => format!("{dir}/{lock_name}"),
    }
}

fn refresh_staged(
    run: &dx_update::backend::StagedRun,
    runner: &dyn dx_process::Runner,
    workspace: &std::path::Path,
    set: &str,
    subject: &str,
    manifest: &str,
    kept: &str,
) -> Result<(), DxError> {
    let mut launch = |argv: &[String], env: &[(String, String)]| {
        let env_refs: Vec<(&str, &str)> = env
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        Ok(super::staged::ToolRun {
            launched: runner.run(argv, workspace, &env_refs),
            wrote: None,
        })
    };
    let dir = manifest.rsplit_once('/').map_or(".", |(dir, _)| dir);
    let next = format!("run `go mod tidy` in {dir}, then `dx update {set}`");
    match super::staged::run_staged_core(run, workspace, subject, "refresh", &mut launch) {
        Ok(differing) => super::staged::write_outputs(workspace, differing).map_err(|error| {
            DxError::new(
                error.kind(),
                format!("failed to refresh {subject}: {error} ({kept}); {next}"),
            )
        }),
        Err(super::staged::StagedError::Failed { message, code: _ }) => {
            Err(DxError::failure(format!("{message} ({kept}); {next}")))
        }
        Err(super::staged::StagedError::Exit(_)) => Err(DxError::failure(format!(
            "failed to refresh {subject} ({kept}); {next}"
        ))),
    }
}

fn launch_refresh(
    runner: &dyn dx_process::Runner,
    argv: &[String],
    env: &[(String, String)],
    cwd: &std::path::Path,
    subject: &str,
    tool: &str,
    kept: &str,
) -> Result<(), DxError> {
    let env_refs: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    match runner.run(argv, cwd, &env_refs) {
        Err(error) => Err(DxError::failure(format!(
            "failed to refresh {subject}: failed to launch {tool}: {error} ({kept})"
        ))),
        Ok(status) => match status.code {
            Some(0) => Ok(()),
            Some(code) => Err(DxError::failure(format!(
                "failed to refresh {subject}: {tool} exited {code} ({kept})"
            ))),
            None => Err(DxError::failure(format!(
                "failed to refresh {subject}: {tool} terminated by signal ({kept})"
            ))),
        },
    }
}

fn edited_notice(edit: &DepEdit<'_>, manifest: &str, message: &str) -> NoticeEvent {
    NoticeEvent {
        related_command: Some(edit.verb.command.to_owned()),
        scope: Some(vec![edit.selector.to_owned()]),
        path: Some(manifest.to_owned()),
        ..NoticeEvent::info(edit.verb.notice_code, message)
    }
}

fn emit_refreshed(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    manifest: &str,
    refreshed_message: &str,
    set_name: &str,
    verbose: bool,
) -> Result<(), i32> {
    if invocation.output == OutputMode::Json {
        emit_built(
            out,
            notice_event(&edited_notice(edit, manifest, &edit.edited)),
        )?;
        emit_built(
            out,
            notice_event(&NoticeEvent {
                related_command: Some("update".to_owned()),
                scope: Some(vec![set_name.to_owned()]),
                ..NoticeEvent::info(CODE_UPDATE_SET_SUCCESS, refreshed_message)
            }),
        )?;
        let finished = command_finished(
            0,
            &FinishedCounts {
                results_complete: Some(true),
                ..FinishedCounts::default()
            },
        );
        emit_event(out, &finished)?;
    } else if verbose {
        check_stdout_write(writeln!(out, "{refreshed_message}"))?;
    }
    Ok(())
}

fn refresh_failed(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
    manifest: &str,
    error: &DxError,
) -> i32 {
    let message = error.message();
    let code = if message.contains(CODE_OFFLINE_REQUIRED) {
        CODE_OFFLINE_REQUIRED
    } else if message.contains(CODE_FROZEN_LOCKED) {
        CODE_FROZEN_LOCKED
    } else {
        CODE_UPDATE_FAILED
    };
    dx_output::write_stderr(err, format_args!("dx: {code}: {message}\n"));
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_built(
            out,
            notice_event(&edited_notice(edit, manifest, &edit.edited)),
        ) {
            return exit;
        }
        if let Err(exit) = emit_built(out, error_event(code, message, None, None, Some("execute")))
        {
            return exit;
        }
        let finished = command_finished(
            error.exit_code(),
            &FinishedCounts {
                results_complete: Some(false),
                ..FinishedCounts::default()
            },
        );
        if let Err(exit) = emit_event(out, &finished) {
            return exit;
        }
    }
    error.exit_code()
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the value is built for this one call"
)]
fn backend_failed(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
    manifest: &str,
    error: dx_update::backend::BackendError,
) -> i32 {
    refresh_failed(
        edit,
        invocation,
        out,
        err,
        manifest,
        &DxError::failure(format!(
            "failed to refresh {}: {error} ({})",
            edit.selector, edit.kept
        )),
    )
}

fn refresh_plan(
    workspace: &std::path::Path,
    invocation: &Invocation,
    target: &dx_update::edit::DepTarget,
    tools: Option<(&dyn dx_process::Runner, &dyn dx_plan::resolve::QueryRunner)>,
) -> Option<(
    String,
    Result<RefreshPlan, dx_update::backend::BackendError>,
)> {
    let configured = target.configured.as_ref()?;
    let name = configured.name.clone();
    let gone = || dx_update::backend::BackendError::Unsupported {
        set: name.clone(),
        reason: "the dependency set is no longer in MODULE.bazel",
    };
    let resolved = match dx_adopt::dependency_sets::load(workspace) {
        Ok(Some(registry)) => {
            dx_adopt::dependency_sets::resolve(&registry, core::slice::from_ref(&name))
        }
        _ => return Some((name.clone(), Err(gone()))),
    };
    let Some(set) = resolved.ok().and_then(|mut all| all.pop()).map(|t| t.set) else {
        return Some((name.clone(), Err(gone())));
    };
    let (request, closure) = match configured.kind {
        dx_update::edit::ConfiguredKind::Bazel => {
            let plan = dx_update::backend::plan_configured_bazel_lock(
                &set,
                invocation.offline,
                invocation.frozen,
                &invocation.bazel_head(),
            );
            return Some((name, plan.map(RefreshPlan::InDir)));
        }
        dx_update::edit::ConfiguredKind::Npm
        | dx_update::edit::ConfiguredKind::Cpan
        | dx_update::edit::ConfiguredKind::Pub
        | dx_update::edit::ConfiguredKind::Composer
        | dx_update::edit::ConfiguredKind::SwiftPm
        | dx_update::edit::ConfiguredKind::Opam
        | dx_update::edit::ConfiguredKind::Hex
        | dx_update::edit::ConfiguredKind::Julia => (
            dx_adopt::dependency_sets::Selection::Packages(vec![target.package.clone()]),
            dx_update::backend::UvClosure::default(),
        ),
        dx_update::edit::ConfiguredKind::Cargo
        | dx_update::edit::ConfiguredKind::Maven
        | dx_update::edit::ConfiguredKind::Cabal
        | dx_update::edit::ConfiguredKind::Go => (
            dx_adopt::dependency_sets::Selection::Full,
            dx_update::backend::UvClosure::default(),
        ),
        dx_update::edit::ConfiguredKind::Ruby => {
            let plan = dx_update::backend::plan_ruby_lock(
                workspace,
                &set,
                &target.package,
                invocation.offline,
                invocation.frozen,
                &invocation.bazel_head(),
            );
            return Some((name, plan.map(RefreshPlan::InDir)));
        }
        dx_update::edit::ConfiguredKind::Nuget => return None,
        dx_update::edit::ConfiguredKind::Uv => (
            dx_adopt::dependency_sets::Selection::Full,
            match tools {
                Some((runner, query_runner)) if !invocation.offline && !invocation.frozen => {
                    dx_exec_reports::uv_tools::configured_uv_closure(
                        runner,
                        query_runner,
                        workspace,
                        &invocation.bazel_startup_options,
                        invocation.offline,
                    )
                }
                _ => dx_update::backend::UvClosure::default(),
            },
        ),
    };
    let plan = dx_update::backend::plan_configured(
        workspace,
        &set,
        &request,
        invocation.offline,
        invocation.frozen,
        &invocation.bazel_head(),
        &closure,
    );
    Some((name, plan.map(RefreshPlan::Backend)))
}

enum RefreshPlan {
    Backend(dx_update::backend::BackendPlan),
    InDir(dx_update::backend::DirRun),
}

fn manifest_need(
    ecosystem: dx_adopt::dependency_sets::Ecosystem,
    kind: dx_update::edit::ConfiguredKind,
) -> String {
    use dx_adopt::dependency_sets::Ecosystem;
    use dx_update::edit::ConfiguredKind;
    match kind {
        ConfiguredKind::Cargo => format!("at least one {}", ecosystem.manifest_name()),
        ConfiguredKind::Maven => format!("exactly one {}", Ecosystem::Bazel.manifest_name()),
        ConfiguredKind::Composer => "exactly one composer manifest".to_owned(),
        ConfiguredKind::Cabal => "exactly one .cabal file".to_owned(),
        ConfiguredKind::Opam => "exactly one .opam file".to_owned(),
        ConfiguredKind::Npm
        | ConfiguredKind::Uv
        | ConfiguredKind::Bazel
        | ConfiguredKind::Nuget
        | ConfiguredKind::Go
        | ConfiguredKind::Ruby
        | ConfiguredKind::Cpan
        | ConfiguredKind::Pub
        | ConfiguredKind::Julia
        | ConfiguredKind::SwiftPm
        | ConfiguredKind::Hex => format!("exactly one {}", ecosystem.manifest_name()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_exec_core::common::{CODE_INVALID_RESULT, CODE_UPDATE_WIDEN_FAILED};
    use std::io;

    const VERB: EditVerb = EditVerb {
        command: "update",
        noun: "widen",
        notice_code: "update_widened",
        failure_code: CODE_UPDATE_WIDEN_FAILED,
        noop_note: "pinned module lock; no-op success",
    };

    fn json_invocation() -> Invocation {
        dx_plan::args::parse(&dx_testing::cli::strings(&[
            "update",
            "cargo:anyhow",
            "1.2.3",
            "--output=json",
        ]))
        .expect("parse")
    }

    fn target() -> dx_update::edit::DepTarget {
        dx_update::edit::DepTarget {
            set: dx_update::edit::UpdateSet::Cargo,
            package: "anyhow".to_owned(),
            manifest: None,
            configured: None,
        }
    }

    fn edit(target: &dx_update::edit::DepTarget) -> DepEdit<'_> {
        DepEdit {
            verb: &VERB,
            target,
            selector: "cargo:anyhow",
            edited: "widened cargo:anyhow to 1.2.3 in the manifest".to_owned(),
            kept: "widen kept in the manifest".to_owned(),
        }
    }

    #[test]
    fn refresh_failed_with_an_empty_message_ends_the_stream_once() {
        let target = target();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = refresh_failed(
            &edit(&target),
            &json_invocation(),
            &mut out,
            &mut err,
            "manifest",
            &DxError::failure(""),
        );
        assert_eq!(code, dx_process::operational_code());
        let events: Vec<serde_json::Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let kinds: Vec<&str> = events
            .iter()
            .map(|event| event["event"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["notice", "error", "command_finished"], "{events:?}");
        assert_eq!(events[1]["code"], CODE_INVALID_RESULT);
    }

    #[test]
    fn refresh_failed_returns_the_stdout_code_when_stdout_breaks() {
        let target = target();
        let mut err = Vec::new();
        let code = refresh_failed(
            &edit(&target),
            &json_invocation(),
            &mut dx_test_scratch::FailingWriter(io::ErrorKind::BrokenPipe),
            &mut err,
            "manifest",
            &DxError::failure("failed to refresh cargo:anyhow"),
        );
        assert_eq!(code, dx_process::broken_pipe_code());
    }

    #[cfg(unix)]
    mod pins_regeneration {
        use super::*;

        struct Regenerates {
            seen: core::cell::RefCell<Vec<(Vec<String>, String)>>,
            code: i32,
        }

        impl dx_process::Runner for Regenerates {
            fn run(
                &self,
                argv: &[String],
                cwd: &std::path::Path,
                _env: &[(&str, &str)],
            ) -> io::Result<dx_process::ChildStatus> {
                let pins = std::fs::read_to_string(cwd.join("pins.json")).unwrap();
                self.seen.borrow_mut().push((argv.to_vec(), pins));
                Ok(dx_process::ChildStatus::exited(self.code))
            }
        }

        fn pins_target() -> dx_update::edit::DepTarget {
            dx_update::edit::DepTarget {
                set: dx_update::edit::UpdateSet::Pins,
                package: "php".to_owned(),
                manifest: None,
                configured: None,
            }
        }

        fn bump(workspace: &std::path::Path, runner: &Regenerates) -> i32 {
            let target = pins_target();
            let invocation = dx_plan::args::parse(&dx_testing::cli::strings(&[
                "update", "pins:php", "9.9.9", "--apply",
            ]))
            .expect("parse");
            let io = EditIo {
                workspace,
                runner,
                query_runner: &crate::test_env::NoQuery,
                out: &mut Vec::new(),
                err: &mut Vec::new(),
            };
            write_and_refresh(
                &edit(&target),
                &invocation,
                io,
                &[(
                    "pins.json".to_owned(),
                    "{\"version\": \"9.9.9\"}\n".to_owned(),
                )],
                false,
            )
        }

        #[test]
        fn a_pins_bump_regenerates_pins_data_from_the_new_pins() {
            let env = crate::test_env::TestEnv::new("pins-regenerate");
            std::fs::create_dir_all(env.workspace.join("core/private")).unwrap();
            std::fs::write(env.workspace.join(dx_update::pins::DATA_FILE), "").unwrap();
            std::fs::write(
                env.workspace.join("pins.json"),
                "{\"version\": \"1.0.0\"}\n",
            )
            .unwrap();
            let runner = Regenerates {
                seen: Default::default(),
                code: 0,
            };
            assert_eq!(bump(&env.workspace, &runner), 0);
            let seen = runner.seen.borrow();
            assert_eq!(seen.len(), 1, "{seen:?}");
            assert_eq!(
                seen[0].0.first().map(String::as_str),
                dx_process::BazelHead::default()
                    .argv("run")
                    .first()
                    .map(String::as_str)
            );
            assert!(seen[0].0.contains(&"run".to_owned()), "{seen:?}");
            assert_eq!(
                seen[0].0.last().map(String::as_str),
                Some(dx_update::pins::DATA_TARGET)
            );
            assert!(
                seen[0].1.contains("9.9.9"),
                "pins.json is written before regenerating"
            );
        }

        #[test]
        fn a_failing_generator_fails_the_pins_bump() {
            let env = crate::test_env::TestEnv::new("pins-regenerate-fails");
            std::fs::create_dir_all(env.workspace.join("core/private")).unwrap();
            std::fs::write(env.workspace.join(dx_update::pins::DATA_FILE), "").unwrap();
            std::fs::write(env.workspace.join("pins.json"), "{}\n").unwrap();
            let runner = Regenerates {
                seen: Default::default(),
                code: 3,
            };
            assert_eq!(
                bump(&env.workspace, &runner),
                dx_process::operational_code()
            );
        }

        #[test]
        fn a_workspace_without_pins_data_regenerates_nothing() {
            let env = crate::test_env::TestEnv::new("pins-no-data");
            std::fs::write(env.workspace.join("pins.json"), "{}\n").unwrap();
            let runner = Regenerates {
                seen: Default::default(),
                code: 0,
            };
            assert_eq!(bump(&env.workspace, &runner), 0);
            assert!(runner.seen.borrow().is_empty());
        }
    }
}
