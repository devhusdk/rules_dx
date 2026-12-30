use super::guard::{FileGuard, Rollback, package_manifests};
use super::npm_peers::PeerWatch;
use super::step;
use alloc::collections::BTreeSet;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_adopt::dependency_sets::Selection;
use dx_adopt::lock_hubs;
use dx_adopt::module_lock;
use dx_adopt::module_lock::LockCheckError;
use dx_ecosystems::UpdateSet;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, Location};
use dx_exec_core::common::{
    check_stdout_write, dependency_sets_failed, emit_built, emit_event, operational,
    report_dx_error,
};
use dx_exec_core::failure::{Failure, report_failure};
use dx_exec_core::module_graph;
use dx_exec_reports::uv_tools;
use dx_output::{FinishedCounts, NoticeEvent, OutputMode, command_finished, notice_event};
use dx_path_resolve::workspace;
use dx_plan::args::{Command, Invocation};
use dx_plan::resolve::QueryRunner;
use dx_process::root_lock;
use dx_update::backend;
use dx_update::backend::BackendError;
use dx_update::backend::BackendPlan;
use dx_update::backend::DirRun;
use dx_update::backend::StagedRun;
use dx_update::backend::StagedTool;
use dx_update::backend::UvClosure;
use dx_update::edit::ConfiguredKind;
use dx_update::edit::DepTarget;
use dx_update::pins;
use dx_update::pins::DigestSources;
use std::env;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

const MODULE_BAZEL: &str = "MODULE.bazel";
const MODULE_BAZEL_LOCK: &str = "MODULE.bazel.lock";

pub(crate) struct EditVerb {
    pub command: &'static str,
    pub failure_code: ErrorCode,
    pub noop_note: &'static str,
    pub notice_code: NoticeCode,
    pub noun: &'static str,
    pub whole_set: bool,
}

impl EditVerb {
    fn refresh_command(&self, target: &DepTarget) -> String {
        if self.whole_set && target.configured.is_some() && !target.is_configured_bazel() {
            format!("dx update --apply {}", self.refresh_selector(target))
        } else {
            target.refresh_command()
        }
    }

    fn refresh_selector(&self, target: &DepTarget) -> String {
        target
            .configured
            .as_ref()
            .filter(|_| self.whole_set)
            .map_or_else(|| target.refresh_selector(), |set| set.name.clone())
    }
}

pub(crate) struct ModulePin {
    pub module: String,
    pub version: String,
}

impl ModulePin {
    pub(crate) fn of(target: &DepTarget, version: &str) -> Option<Self> {
        let is_bazel = target.is_configured_bazel()
            || (target.configured.is_none() && target.set == UpdateSet::Bazel);
        is_bazel.then(|| Self {
            module: target.package.clone(),
            version: version.to_owned(),
        })
    }
}

fn module_roots(workspace: &Path, planned: &[(String, String)]) -> BTreeSet<PathBuf> {
    planned
        .iter()
        .map(|(manifest, _)| Path::new(manifest))
        .filter(|manifest| manifest.to_string_lossy().ends_with(MODULE_BAZEL))
        .filter_map(|manifest| {
            manifest
                .ancestors()
                .skip(1)
                .find(|folder| workspace.join(folder).join(MODULE_BAZEL).is_file())
                .map(Path::to_owned)
        })
        .collect()
}

pub(crate) struct DepEdit<'input> {
    pub digest_sources: DigestSources,
    pub edited: String,
    pub kept: String,
    pub pin: Option<ModulePin>,
    pub selector: &'input str,
    pub target: &'input DepTarget,
    pub verb: &'input EditVerb,
}

pub(crate) struct ConfiguredTarget {
    pub kind: ConfiguredKind,
    pub manifests: Vec<String>,
    pub name: String,
    pub repository: Option<String>,
    pub resolved: ResolvedSet,
}

pub(crate) struct EditIo<'input> {
    pub err: &'input mut dyn Write,
    pub out: &'input mut dyn Write,
    pub query_runner: &'input dyn QueryRunner,
    pub runner: &'input dyn dx_process::Runner,
    pub workspace: &'input Path,
}

pub(crate) fn kept_note(verb: &EditVerb, manifest: &str, target: &DepTarget) -> String {
    let kept = format!("{} kept in {manifest}", verb.noun);
    if target.needs_update_refresh() {
        format!("{kept}; run `{}` to lock it", verb.refresh_command(target))
    } else {
        kept
    }
}

enum RefreshPlan {
    Backend(BackendPlan),
    InDir(DirRun),
}

pub(crate) fn unknown_set_error(workspace: &Path, head: &str) -> String {
    let mut names: Vec<String> = match dependency_sets::load(workspace) {
        Ok(Some(registry)) => registry.names().into_iter().map(String::from).collect(),
        Ok(None) => Vec::new(),
        Err(error) => return format!("cannot look up dependency set \"{head}\": {error}"),
    };
    names.sort();
    names.extend(UpdateSet::builtin_names().into_iter().map(String::from));
    let mut message = format!(
        "unknown dependency set \"{head}\"; expected {}",
        names.join(", ")
    );
    let reasons = unwired_reasons(workspace, head);
    let reasons = if reasons.is_empty() {
        wiring_step(workspace, head).into_iter().collect()
    } else {
        reasons
    };
    for reason in reasons {
        message.push('\n');
        message.push_str(&reason);
    }
    message
}

fn wiring_step(workspace: &Path, set: &str) -> Option<String> {
    let manifest = lock_hubs::manifest_of_set(set)?;
    Some(if workspace.join(manifest).exists() {
        format!(
            "run `dx generate --apply` to add the {set} set from {manifest}, then run this again; if {manifest} lists no dependency yet, first add one there by hand"
        )
    } else {
        format!("to start the {set} set, create {manifest}, then run `dx generate --apply`")
    })
}

fn unwired_reasons(workspace: &Path, set: &str) -> Vec<String> {
    let Some(manifest) = lock_hubs::manifest_of_set(set) else {
        return Vec::new();
    };
    match dx_adopt::plan_lock_hubs(&SourceTree::changing(workspace)) {
        Ok(hubs) => {
            let prefix = format!("{manifest} ");
            let mut reasons = hubs.notes;
            reasons.extend(hubs.unread);
            reasons.retain(|reason| reason.starts_with(&prefix));
            reasons
        }
        Err(error) => vec![format!("{manifest} not checked: {error}")],
    }
}

pub(crate) const fn configured_kind(ecosystem: Ecosystem, foreign: bool) -> Option<ConfiguredKind> {
    match ecosystem {
        Ecosystem::Bazel => Some(ConfiguredKind::Bazel),
        Ecosystem::Uv if foreign => Some(ConfiguredKind::Uv),
        Ecosystem::Npm if foreign => Some(ConfiguredKind::Npm),
        Ecosystem::Cargo if foreign => Some(ConfiguredKind::Cargo),
        Ecosystem::Maven if foreign => Some(ConfiguredKind::Maven),
        Ecosystem::Nuget if foreign => Some(ConfiguredKind::Nuget),
        Ecosystem::Go if foreign => Some(ConfiguredKind::Go),
        Ecosystem::Ruby if foreign => Some(ConfiguredKind::Ruby),
        Ecosystem::Cpan if foreign => Some(ConfiguredKind::Cpan),
        Ecosystem::Pub if foreign => Some(ConfiguredKind::Pub),
        Ecosystem::Julia if foreign => Some(ConfiguredKind::Julia),
        Ecosystem::Composer if foreign => Some(ConfiguredKind::Composer),
        Ecosystem::Cabal if foreign => Some(ConfiguredKind::Cabal),
        Ecosystem::SwiftPm if foreign => Some(ConfiguredKind::SwiftPm),
        Ecosystem::Opam if foreign => Some(ConfiguredKind::Opam),
        Ecosystem::Hex if foreign => Some(ConfiguredKind::Hex),
        Ecosystem::Uv
        | Ecosystem::Npm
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
        | Ecosystem::Apt
        | Ecosystem::Deno
        | Ecosystem::Terraform => None,
    }
}

pub(crate) fn configured_set(
    verb: &EditVerb,
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    foreign: bool,
) -> Result<Option<ConfiguredTarget>, i32> {
    let registry = match dependency_sets::load(workspace) {
        Ok(Some(registry)) => registry,
        Ok(None) => return Ok(None),
        Err(error) => return Err(dependency_sets_failed(invocation.output, out, err, &error)),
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
        (_, Some(kind_next)) => {
            let manifests =
                package_manifests(workspace, set.ecosystem, &set.manifests).map_err(|error| {
                    report_dx_error(invocation.output, out, err, verb.failure_code, &error)
                })?;
            let arity_ok =
                if kind_next.grammar().spans_manifests() || invocation.command != Command::Update {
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
                        manifest_need(set.ecosystem, kind_next, manifests.is_empty()),
                        set.name
                    ),
                ));
            }
            Ok(Some(ConfiguredTarget {
                resolved: ResolvedSet::of(set),
                name: set.name.clone(),
                manifests,
                kind: kind_next,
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
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    target: &DepTarget,
    selector: &str,
) -> Result<(), i32> {
    if invocation.offline
        && target.needs_update_refresh()
        && let Some((_, Err(BackendError::OfflineRequired { .. }))) =
            refresh_plan(workspace, invocation, target, None)
    {
        return Err(operational(
            invocation,
            out,
            err,
            ErrorCode::OfflineRequired,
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
        return Err(report_dx_error(
            invocation.output,
            out,
            err,
            verb.failure_code,
            &refusal.reworded(format!(
                "cannot refresh {selector}: {refusal} (no {} performed)",
                verb.noun
            )),
        ));
    }
    if (target.is_configured_bazel()
        || matches!(&target.configured, Some(set) if matches!(
            set.kind,
            ConfiguredKind::Cargo
                | ConfiguredKind::Maven
                | ConfiguredKind::Go
        )))
        && let Some((_, Err(BackendError::Unsupported { reason, .. }))) =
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

fn hub_gate_refusal(workspace: &Path, target: &DepTarget) -> Option<DxError> {
    let configured = target.configured.as_ref()?;
    if !matches!(
        configured.kind,
        ConfiguredKind::Cargo | ConfiguredKind::Maven | ConfiguredKind::Go
    ) {
        return None;
    }
    let registry = match dependency_sets::load(workspace) {
        Ok(found) => found?,
        Err(error) => return Some((&error).into()),
    };
    let set = registry.find(&configured.name)?;
    let set_next = ResolvedSet::of(set);
    let checked = dependency_sets::check_files(workspace, &set_next, false)
        .and_then(|()| dependency_sets::check_backend_settings(workspace, &set_next));
    if let Err(error) = checked {
        return Some((&error).into());
    }
    backend::host_env_refusal(&set_next, false, &|key| env::var_os(key).is_some())
        .map(|error| DxError::failure(error.coded()))
}

fn write_failure(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    edit: &DepEdit<'_>,
    manifest: Option<&str>,
    error: &io::Error,
) -> i32 {
    let shown = manifest.unwrap_or("the manifests");
    report_dx_error(
        invocation.output,
        out,
        err,
        edit.verb.failure_code,
        &DxError::from_io(
            format!(
                "failed to {} {}: cannot write {shown}: {error}",
                edit.verb.noun, edit.selector
            ),
            error,
        )
        .with_location(manifest.map(Location::new)),
    )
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
    let mut targets = Vec::with_capacity(planned.len());
    for (manifest, text) in planned {
        match workspace::resolve_target_in_workspace(workspace, manifest) {
            Ok(target) => targets.push((target, text.as_bytes(), manifest)),
            Err(error) => {
                return write_failure(invocation, out, err, edit, Some(manifest.as_str()), &error);
            }
        }
    }
    let batch: Vec<(&Path, &[u8])> = targets
        .iter()
        .map(|(target, bytes, _)| (target.as_path(), *bytes))
        .collect();
    let pins_guard = (request.set == UpdateSet::Pins).then(|| {
        let manifests = planned.iter().map(|(manifest, _)| manifest.as_str());
        FileGuard::take(workspace, manifests.chain([pins::QUALITY_LOCK]))
    });
    let checked = edit
        .pin
        .as_ref()
        .filter(|_| !invocation.offline)
        .map(|pin| {
            let roots = module_roots(workspace, planned);
            let locks: Vec<String> = roots
                .iter()
                .map(|root| root.join(MODULE_BAZEL_LOCK).to_string_lossy().into_owned())
                .collect();
            let manifests = planned.iter().map(|(manifest, _)| manifest.as_str());
            let guard =
                FileGuard::take(workspace, manifests.chain(locks.iter().map(String::as_str)));
            (pin, roots, guard)
        });
    if let Err((failed, error)) = dx_atomic_fs::write_user_files(&batch) {
        let manifest = targets
            .iter()
            .find(|(target, _, _)| *target == failed)
            .map(|&(_, _, name)| name.as_str());
        return write_failure(invocation, out, err, edit, manifest, &error);
    }
    if let Some((pin, roots, guard)) = checked
        && let Err(problem) = roots.iter().try_for_each(|root| {
            graph_takes(
                pin,
                &invocation.bazel_head(),
                query_runner,
                &workspace.join(root),
            )
        })
    {
        let rollback = guard.restore_written(workspace, planned);
        let failure = with_rollback(DxError::failure(problem), &rollback);
        return report_dx_error(
            invocation.output,
            out,
            err,
            verb.failure_code,
            &failure.reworded(format!(
                "failed to {} {}: {failure}",
                verb.noun, edit.selector
            )),
        );
    }
    let mut sources = edit.digest_sources.clone();
    if let Some(guard) = pins_guard {
        match regenerate_pins(
            runner,
            workspace,
            &invocation.bazel_head(),
            &request.package,
        ) {
            Ok(Some(locked)) if !locked.is_empty() => sources = locked,
            Ok(_) => {}
            Err(error) => {
                let failure = with_rollback(error, &guard.restore(workspace));
                return report_dx_error(
                    invocation.output,
                    out,
                    err,
                    verb.failure_code,
                    &failure.reworded(format!(
                        "failed to {} {}: {failure}",
                        verb.noun, edit.selector
                    )),
                );
            }
        }
    }
    let manifest = planned
        .iter()
        .map(|manifest_row| {
            let (ref manifest, _) = *manifest_row;
            manifest.as_str()
        })
        .collect::<Vec<_>>()
        .join(", ");
    let manifest_ref = manifest.as_str();
    if !request.needs_update_refresh() {
        let edited = format!("{}{}", edit.edited, sources.note());
        return report_edit_only(edit, &edited, invocation, out, manifest_ref, verbose);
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
            return report_plan_failure(
                edit,
                invocation,
                out,
                err,
                manifest_ref,
                &update_name,
                error,
            );
        }
    };
    let io_next = EditIo {
        err,
        out,
        query_runner,
        runner,
        workspace,
    };
    run_refresh(
        edit,
        invocation,
        io_next,
        manifest_ref,
        &update_name,
        plan,
        verbose,
    )
}

fn graph_takes(
    pin: &ModulePin,
    head: &dx_process::BazelHead,
    query_runner: &dyn QueryRunner,
    root: &Path,
) -> Result<(), String> {
    let ModulePin { module, version } = pin;
    match module_graph::versions(head, query_runner, root)?.get(module) {
        Some(needed) if !needed.is_empty() && needed != version => Err(format!(
            "the module graph uses {module} {needed}, not {version}; use {needed}, or change what asks for it"
        )),
        Some(_) | None => Ok(()),
    }
}

pub(crate) fn regenerate_pins(
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    head: &dx_process::BazelHead,
    package: &str,
) -> Result<Option<DigestSources>, DxError> {
    let mut generators = Vec::new();
    if let (pins::QUALITY_FILE, Some(tool)) = pins::split(package) {
        generators.push(vec![pins::QUALITY_LOCK_TARGET, "--", "--tool", tool]);
    }
    if pins::has_file(workspace, pins::GENERATED_BUILD)? {
        generators.push(vec![pins::GENERATED_TARGET]);
    }
    for args in &generators {
        run_generator(runner, workspace, head, args)?;
    }
    if generators.is_empty() {
        return Ok(None);
    }
    pins::locked_sources(workspace, package).map(Some)
}

fn run_generator(
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    head: &dx_process::BazelHead,
    args: &[&str],
) -> Result<(), DxError> {
    let generator = args.join(" ");
    let mut command = head.argv("run");
    command.extend(args.iter().map(|&arg| arg.to_owned()));
    let status = runner
        .run(&command, workspace, &[])
        .map_err(|error| DxError::from_io(format!("cannot run {generator}"), &error))?;
    match status.code {
        Some(0) => Ok(()),
        Some(code) => Err(DxError::failure(format!("{generator} exited {code}"))),
        None => Err(DxError::failure(format!(
            "{generator} terminated by signal"
        ))),
    }
}

fn report_edit_only(
    edit: &DepEdit<'_>,
    edited: &str,
    invocation: &Invocation,
    out: &mut dyn Write,
    manifest: &str,
    verbose: bool,
) -> i32 {
    let message = format!("{edited} (then run preset flag-diff review plus `bazel build //...`)");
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
    out: &mut dyn Write,
    err: &mut dyn Write,
    manifest: &str,
    update_name: &str,
    error: BackendError,
) -> i32 {
    match error {
        BackendError::Unsupported { reason, .. } => refresh_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            ErrorCode::UpdateFailed,
            &DxError::failure(format!("unsupported refresh: {reason}")),
        ),
        BackendError::OfflineRequired { .. } => backend_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            ErrorCode::OfflineRequired,
            &BackendError::OfflineRequired {
                set: update_name.to_owned(),
            },
        ),
        unavailable @ (BackendError::BackendUnavailable { .. }
        | BackendError::NoCacheDir { .. }
        | BackendError::NonUtf8Path { .. }
        | BackendError::OutsidePath { .. }
        | BackendError::Hubs { .. }) => refresh_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            ErrorCode::UpdateFailed,
            &DxError::failure(unavailable.coded()).with_location(unavailable.location().cloned()),
        ),
        unread @ (BackendError::Graph { .. } | BackendError::Read { .. }) => refresh_failed(
            edit,
            invocation,
            out,
            err,
            manifest,
            ErrorCode::UpdateFailed,
            &DxError::from(unread),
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
        ..
    } = io;
    let verb = edit.verb;
    let request = edit.target;
    let update_selector = verb.refresh_selector(request);
    let refresh_command = verb.refresh_command(request);
    let ran = if request
        .configured
        .as_ref()
        .is_some_and(|set| set.kind == ConfiguredKind::Cargo)
    {
        "cargo update --workspace"
    } else {
        &refresh_command
    };
    let refreshed = |note: &str| {
        format!(
            "{} and refreshed {update_selector} via `{ran}` automatically ({note})",
            edit.edited
        )
    };
    let kept = &edit.kept;
    let dir_lock = match plan {
        RefreshPlan::InDir(ref run) => Some(in_dir_lock(request, &run.dir)),
        RefreshPlan::Backend(_) => None,
    };
    let guard = match guard_locks(workspace, update_name, dir_lock.as_deref()) {
        Ok(guard) => guard,
        Err(error) => {
            let code = ErrorCode::UpdateFailed;
            return refresh_failed(edit, invocation, out, err, manifest, code, &error);
        }
    };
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
        .unwrap_or(0i32),
        Err(failure) => {
            let manifests = [manifest.to_owned()];
            let failure = match dependency_sets::python_advice(workspace, &manifests) {
                Some(advice) => failure.reworded(format!("{}; {advice}", failure.message())),
                None => failure,
            };
            refresh_failed(
                edit,
                invocation,
                out,
                err,
                manifest,
                ErrorCode::UpdateFailed,
                &with_rollback(failure, &guard.restore(workspace)),
            )
        }
    };
    let resolved = dependency_sets::load(workspace)
        .ok()
        .flatten()
        .and_then(|sets| sets.find(update_name).map(ResolvedSet::of));
    let peers = resolved
        .as_ref()
        .map(|set| (set, PeerWatch::take(workspace, set)));
    match plan {
        RefreshPlan::Backend(BackendPlan::Noop) => finish(Ok(()), refreshed(verb.noop_note)),
        RefreshPlan::Backend(BackendPlan::Staged(run)) => {
            match refresh_staged(
                &run,
                runner,
                workspace,
                &update_selector,
                request.target_manifest(),
                kept,
            ) {
                Ok(locks) if locks.is_empty() => finish(
                    Ok(()),
                    format!(
                        "{} and refreshed {update_selector} via `{refresh_command}` automatically",
                        edit.edited
                    ),
                ),
                Ok(locks) => finish(
                    Ok(()),
                    refreshed(&format!("{} regenerated", locks.join(", "))),
                ),
                Err(failure) => finish(Err(failure), String::new()),
            }
        }
        RefreshPlan::Backend(BackendPlan::Run { argv, env }) => {
            let result = launch_refresh(
                runner,
                &argv,
                &env,
                workspace,
                &update_selector,
                &step::label(&argv),
                kept,
            )
            .and_then(|()| {
                let Some((set, ref watch)) = peers else {
                    return Ok(());
                };
                let head = invocation.bazel_head();
                watch.settle(workspace, &head, set, &mut |run| {
                    launch_refresh(
                        runner,
                        &run.argv,
                        &run.env,
                        workspace,
                        &update_selector,
                        &step::label(&run.argv),
                        kept,
                    )
                })
            });
            finish(result, refreshed("resolver-owned"))
        }
        RefreshPlan::Backend(BackendPlan::Sequence(runs)) => {
            let result = runs.iter().try_for_each(|run| {
                launch_refresh(
                    runner,
                    &run.argv,
                    &run.env,
                    workspace,
                    &update_selector,
                    &step::label(&run.argv),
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
                module_lock::check_general_only(&workspace.join(&lock)).map_err(|error| {
                    match error {
                        LockCheckError::Unreadable(message) => {
                            DxError::infra(format!("{message} ({kept})"))
                        }
                        LockCheckError::Invalid(message) => {
                            DxError::failure(format!("{message} ({kept})"))
                        }
                    }
                    .with_location(Some(Location::new(lock.as_str())))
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

fn guard_locks(workspace: &Path, name: &str, dir_lock: Option<&str>) -> Result<FileGuard, DxError> {
    let registry = dependency_sets::load(workspace).map_err(|error| DxError::from(&error))?;
    let locks = registry
        .as_ref()
        .and_then(|sets| sets.find(name))
        .map(|set| set.locks.as_slice())
        .unwrap_or_default();
    let paths = locks.iter().map(String::as_str);
    Ok(FileGuard::take(
        workspace,
        paths.chain([root_lock::ROOT_LOCK]).chain(dir_lock),
    ))
}

fn with_rollback(failure: DxError, rollback: &Rollback) -> DxError {
    match rollback.summary() {
        Some(summary) => failure.reworded(format!("{}; {summary}", failure.message())),
        None => failure,
    }
}

fn in_dir_lock(request: &DepTarget, dir: &str) -> String {
    let lock_name = if request.is_configured_ruby() {
        Ecosystem::Ruby
            .lockfiles()
            .first()
            .map_or("", String::as_str)
    } else {
        "MODULE.bazel.lock"
    };
    match dir {
        "." => lock_name.to_owned(),
        dir_owned => format!("{dir_owned}/{lock_name}"),
    }
}

fn refresh_staged(
    run: &StagedRun,
    runner: &dyn dx_process::Runner,
    workspace: &Path,
    subject: &str,
    manifest: &str,
    kept: &str,
) -> Result<Vec<String>, DxError> {
    let mut launch = |argv: &[String], env: &[(String, String)]| {
        let env_refs: Vec<(&str, &str)> = env
            .iter()
            .map(|key_row| {
                let (ref key, ref value) = *key_row;
                (key.as_str(), value.as_str())
            })
            .collect();
        super::staged::ToolRun {
            launched: runner.run(argv, workspace, &env_refs),
            wrote: None,
        }
    };
    let dir = manifest.rsplit_once('/').map_or(".", |(dir, _)| dir);
    let next = match run.tool {
        StagedTool::GoModDownload => {
            format!("; if go.mod itself is out of date, run `go mod tidy` in {dir} first")
        }
        StagedTool::MixDeps => String::new(),
    };
    let differing =
        match super::staged::run_staged_core(run, workspace, subject, "refresh", &mut launch) {
            Ok(differing) => differing,
            Err(super::staged::StagedError { error, .. }) => {
                return Err(error.reworded(format!("{error} ({kept}){next}")));
            }
        };
    let locks = differing.iter().map(|(rel, _)| rel.clone()).collect();
    super::staged::write_outputs(workspace, differing).map_err(|error| {
        error.reworded(format!(
            "failed to refresh {subject}: {error} ({kept}){next}"
        ))
    })?;
    run.refresh.iter().try_for_each(|refresh| {
        launch_refresh(
            runner,
            &refresh.argv,
            &refresh.env,
            workspace,
            subject,
            &step::label(&refresh.argv),
            kept,
        )
    })?;
    Ok(locks)
}

fn launch_refresh(
    runner: &dyn dx_process::Runner,
    argv: &[String],
    env: &[(String, String)],
    cwd: &Path,
    subject: &str,
    tool: &str,
    kept: &str,
) -> Result<(), DxError> {
    let env_refs: Vec<(&str, &str)> = env
        .iter()
        .map(|key_row| {
            let (ref key, ref value) = *key_row;
            (key.as_str(), value.as_str())
        })
        .collect();
    step::failure(tool, &runner.run(argv, cwd, &env_refs)).map_or(Ok(()), |failure| {
        Err(DxError::new(
            failure.kind,
            format!("failed to refresh {subject}: {} ({kept})", failure.text),
        ))
    })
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
    out: &mut dyn Write,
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
                ..NoticeEvent::info(NoticeCode::UpdateSetSuccess, refreshed_message)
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
    out: &mut dyn Write,
    err: &mut dyn Write,
    manifest: &str,
    code: ErrorCode,
    error: &DxError,
) -> i32 {
    let noticed = if invocation.output == OutputMode::Json {
        emit_built(
            out,
            notice_event(&edited_notice(edit, manifest, &edit.edited)),
        )
    } else {
        Ok(())
    };
    let mut failure = Failure::new(code, error.message(), error.exit_code())
        .with_next(format!(
            "fix the error above and run `{}`.",
            edit.verb.refresh_command(edit.target)
        ))
        .with_location(error.location().cloned())
        .without_usage();
    failure.phase = Some("execute");
    let reported = report_failure(invocation.output, out, err, &failure);
    noticed.err().unwrap_or(reported)
}

fn backend_failed(
    edit: &DepEdit<'_>,
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    manifest: &str,
    code: ErrorCode,
    error: &BackendError,
) -> i32 {
    refresh_failed(
        edit,
        invocation,
        out,
        err,
        manifest,
        code,
        &DxError::failure(format!(
            "failed to refresh {}: {error} ({})",
            edit.selector, edit.kept
        )),
    )
}

fn refresh_plan(
    workspace: &Path,
    invocation: &Invocation,
    target: &DepTarget,
    tools: Option<(&dyn dx_process::Runner, &dyn QueryRunner)>,
) -> Option<(String, Result<RefreshPlan, BackendError>)> {
    let configured = target.configured.as_ref()?;
    let name = configured.name.clone();
    let gone = || BackendError::Unsupported {
        set: name.clone(),
        reason: "the dependency set is no longer in MODULE.bazel",
    };
    let registry = match dependency_sets::load(workspace) {
        Ok(registry) => registry,
        Err(error) => return Some((name, Err(error.into()))),
    };
    let Some(set) = registry
        .as_ref()
        .and_then(|sets| sets.find(&name))
        .map(ResolvedSet::of)
    else {
        return Some((name.clone(), Err(gone())));
    };
    let removes = invocation.command == Command::Remove;
    let wanted = || {
        if removes {
            Selection::Full
        } else {
            Selection::Packages(vec![target.package.clone()])
        }
    };
    let (request, closure) = match configured.kind {
        ConfiguredKind::Bazel => {
            let plan = backend::plan_configured_bazel_lock(
                &set,
                invocation.offline,
                &invocation.bazel_head(),
            );
            return Some((name, plan.map(RefreshPlan::InDir)));
        }
        ConfiguredKind::Npm
        | ConfiguredKind::Cpan
        | ConfiguredKind::Pub
        | ConfiguredKind::Composer
        | ConfiguredKind::SwiftPm
        | ConfiguredKind::Julia
        | ConfiguredKind::Hex => (wanted(), UvClosure::default()),
        ConfiguredKind::Cabal if invocation.command == Command::Update => {
            (wanted(), UvClosure::default())
        }
        ConfiguredKind::Opam => (
            Selection::Packages(vec![target.package.clone()]),
            UvClosure::default(),
        ),
        ConfiguredKind::Cargo => (
            Selection::Full,
            match tools {
                Some((runner, query_runner)) if !invocation.offline => {
                    uv_tools::configured_cargo_closure(
                        runner,
                        query_runner,
                        workspace,
                        &invocation.bazel_startup_options,
                    )
                }
                _ => UvClosure::default(),
            },
        ),
        ConfiguredKind::Maven
        | ConfiguredKind::Cabal
        | ConfiguredKind::Go
        | ConfiguredKind::Nuget => (Selection::Full, UvClosure::default()),
        ConfiguredKind::Ruby => {
            let plan = backend::plan_ruby_lock(
                workspace,
                &set,
                (!removes).then_some(target.package.as_str()),
                invocation.offline,
                &invocation.bazel_head(),
            );
            return Some((name, plan.map(RefreshPlan::InDir)));
        }
        ConfiguredKind::Uv => (
            wanted(),
            match tools {
                Some((runner, query_runner)) if !invocation.offline => {
                    uv_tools::configured_uv_closure(
                        runner,
                        query_runner,
                        workspace,
                        &invocation.bazel_startup_options,
                        invocation.offline,
                    )
                }
                _ => UvClosure::default(),
            },
        ),
    };
    let edits = configured.kind == ConfiguredKind::Cargo
        || matches!(invocation.command, Command::Add | Command::Remove);
    let planner = if edits {
        backend::plan_configured_edit
    } else {
        backend::plan_configured
    };
    let mut plan = planner(&backend::Request {
        workspace,
        set: &set,
        selection: &request,
        offline: invocation.offline,
        head: &invocation.bazel_head(),
        closure: &closure,
    });
    if invocation.command == Command::Add
        && let Ok(BackendPlan::Staged(ref mut run)) = plan
        && run.tool == StagedTool::GoModDownload
    {
        run.added = Some(target.package.clone());
    }
    Some((name, plan.map(RefreshPlan::Backend)))
}

fn manifest_need(ecosystem: Ecosystem, kind: ConfiguredKind, is_missing: bool) -> String {
    match kind {
        ConfiguredKind::Cargo | ConfiguredKind::Npm => {
            format!("at least one {}", ecosystem.manifest_name())
        }
        ConfiguredKind::Composer => "exactly one composer manifest".to_owned(),
        ConfiguredKind::Cabal if is_missing => "a .cabal file".to_owned(),
        ConfiguredKind::Cabal => "exactly one .cabal file".to_owned(),
        ConfiguredKind::Opam => "exactly one .opam file".to_owned(),
        ConfiguredKind::Maven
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
    mod module_pins {
        use super::*;
        use dx_plan::resolve::QueryResult;
        use std::fs;

        struct Resolves(&'static str);

        const ADDED: &str =
            "module(name = \"m\")\nbazel_dep(name = \"fmt\", version = \"11.0.2\")\n";
        const BEFORE: &str = "module(name = \"m\")\n";

        struct Saves(&'static str);

        impl QueryRunner for Saves {
            fn run_query(&self, _argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                fs::write(cwd.join(MODULE_BAZEL), self.0)?;
                Ok(QueryResult {
                    code: Some(1i32),
                    stdout: Vec::new(),
                    stderr: Vec::new(),
                })
            }
        }

        fn add_fmt(
            env: &TestEnv,
            manifest: &str,
            query: &dyn QueryRunner,
            extra: &[&str],
        ) -> (i32, String) {
            let mut words = vec!["add", "bazel:fmt", "11.0.2", "--apply"];
            words.extend(extra);
            let invocation = args::parse(&cli::strings(&words)).expect("parse");
            let target = DepTarget {
                set: UpdateSet::Bazel,
                package: "fmt".to_owned(),
                manifest: None,
                configured: None,
            };
            let verb = EditVerb {
                command: "add",
                failure_code: ErrorCode::PackageEditFailed,
                noop_note: "already declared",
                notice_code: NoticeCode::AddDeclared,
                noun: "add",
                whole_set: false,
            };
            let edit = DepEdit {
                digest_sources: DigestSources::default(),
                edited: "added".to_owned(),
                kept: "kept".to_owned(),
                pin: ModulePin::of(&target, "11.0.2"),
                selector: "bazel:fmt",
                target: &target,
                verb: &verb,
            };
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let io = EditIo {
                err: &mut err,
                out: &mut out,
                query_runner: query,
                runner: &ExitZero,
                workspace: &env.workspace,
            };
            let planned = [(manifest.to_owned(), ADDED.to_owned())];
            let code = write_and_refresh(&edit, &invocation, io, &planned, false);
            (code, String::from_utf8_lossy(&err).into_owned())
        }

        impl QueryRunner for Resolves {
            fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                assert!(
                    !argv.iter().any(|arg| arg.starts_with("--config")),
                    "`bazel mod` takes no build config: {argv:?}"
                );
                fs::write(cwd.join(MODULE_BAZEL_LOCK), "relocked")?;
                let graph =
                    serde_json::json!({"dependencies": [{"name": "fmt", "version": self.0}]});
                Ok(QueryResult {
                    code: Some(i32::from(self.0.is_empty())),
                    stdout: graph.to_string().into_bytes(),
                    stderr: Vec::new(),
                })
            }
        }

        #[test]
        fn a_module_version_the_graph_overrules_leaves_the_files_as_they_were() {
            for (needed, refusal) in [
                ("11.0.2", None),
                ("12.2.0", Some("uses fmt 12.2.0, not 11.0.2")),
                ("", Some("`bazel mod graph` failed")),
            ] {
                let env = TestEnv::new("module-pin");
                fs::write(env.workspace.join(MODULE_BAZEL), BEFORE).unwrap();
                let (code, said) = add_fmt(&env, MODULE_BAZEL, &Resolves(needed), &[]);
                let module = fs::read_to_string(env.workspace.join(MODULE_BAZEL)).unwrap();
                let has_lock = env.workspace.join(MODULE_BAZEL_LOCK).exists();
                if let Some(refusal) = refusal {
                    assert_ne!(code, 0i32, "{needed}: {said}");
                    assert!(said.contains(refusal), "{needed}: {said}");
                    assert_eq!((module.as_str(), has_lock), (BEFORE, false), "{needed}");
                } else {
                    assert_eq!(code, 0i32, "{needed}: {said}");
                    assert_eq!(module, ADDED, "{needed}");
                }
            }
        }

        #[test]
        fn the_module_that_holds_the_edited_file_is_the_one_asked() {
            let env = TestEnv::new("module-pin-nested");
            for file in [
                "MODULE.bazel",
                "sub/MODULE.bazel",
                "sub/deps/a.MODULE.bazel",
            ] {
                dx_test_scratch::write_file(&env.workspace, file, BEFORE);
            }
            let (code, said) = add_fmt(&env, "sub/deps/a.MODULE.bazel", &Resolves("12.2.0"), &[]);
            assert_ne!(code, 0i32, "{said}");
            assert!(
                !env.workspace.join("sub").join(MODULE_BAZEL_LOCK).exists(),
                "{said}"
            );
            assert!(said.contains("sub/deps/a.MODULE.bazel"), "{said}");
        }

        #[test]
        fn a_file_saved_while_bazel_runs_is_not_overwritten() {
            let env = TestEnv::new("module-pin-saved");
            fs::write(env.workspace.join(MODULE_BAZEL), BEFORE).unwrap();
            let (code, said) = add_fmt(&env, MODULE_BAZEL, &Saves("mine\n"), &[]);
            assert_ne!(code, 0i32, "{said}");
            assert!(said.contains("changed while dx ran"), "{said}");
            let module = fs::read_to_string(env.workspace.join(MODULE_BAZEL)).unwrap();
            assert_eq!(module, "mine\n");
        }

        #[test]
        fn offline_keeps_the_edit_without_asking_bazel() {
            let env = TestEnv::new("module-pin-offline");
            fs::write(env.workspace.join(MODULE_BAZEL), BEFORE).unwrap();
            let (code, said) = add_fmt(&env, MODULE_BAZEL, &Saves("mine\n"), &["--offline"]);
            assert_eq!(code, 0i32, "{said}");
            let module = fs::read_to_string(env.workspace.join(MODULE_BAZEL)).unwrap();
            assert_eq!(module, ADDED);
        }
    }

    mod pins_regeneration {
        use super::*;
        use crate::test_env::{CannotStart, LAUNCH_ERRORS, generator_of};
        use core::cell::RefCell;
        use std::fs;

        struct Regenerates {
            code: i32,
            seen: RefCell<Vec<(Vec<String>, String)>>,
        }

        impl dx_process::Runner for Regenerates {
            fn run(
                &self,
                argv: &[String],
                cwd: &Path,
                _env: &[(&str, &str)],
            ) -> io::Result<dx_process::ChildStatus> {
                let pins = fs::read_to_string(cwd.join("pins.json"))?;
                self.seen.borrow_mut().push((argv.to_vec(), pins));
                Ok(dx_process::ChildStatus::exited(self.code))
            }
        }

        #[test]
        fn a_pins_bump_says_where_the_digests_come_from() {
            let env = TestEnv::new("pins-digests");
            let url = "https://example.com/tool-1.0.0.zip";
            let text =
                format!(r#"{{"cells":{{"linux_x86_64":{{"urls":["{url}"]}}}},"version":"1.0.0"}}"#);
            dx_test_scratch::write_file(&env.workspace, "pins.json", &text);
            let no_requests = |asked: &str| Err(DxError::failure(format!("unexpected {asked}")));
            let digest_sources =
                pins::digest_sources(&env.workspace, "pins.json", &no_requests).unwrap();
            let target = DepTarget {
                set: UpdateSet::Pins,
                package: "pins.json".to_owned(),
                manifest: None,
                configured: None,
            };
            for output in ["--output=text", "--output=json"] {
                let words = ["update", "pins:pins.json", "1.0.0", "--apply", output];
                let invocation = args::parse(&cli::strings(&words)).expect("parse");
                let mut out = Vec::new();
                let io = EditIo {
                    workspace: &env.workspace,
                    runner: &ExitZero,
                    query_runner: &NoQuery,
                    out: &mut out,
                    err: &mut Vec::new(),
                };
                let bumped = DepEdit {
                    digest_sources: digest_sources.clone(),
                    ..edit(&target)
                };
                let planned = [("pins.json".to_owned(), text.clone())];
                assert_eq!(
                    write_and_refresh(&bumped, &invocation, io, &planned, true),
                    0i32
                );
                let said = String::from_utf8(out).unwrap();
                let source = format!("digest sources: own download compared with nothing: {url}");
                assert!(said.contains(&source), "{output}: {said}");
            }
        }

        fn bump(workspace: &Path, runner: &dyn dx_process::Runner, package: &str) -> i32 {
            bump_with_errors(workspace, runner, package).0
        }

        fn bump_with_errors(
            workspace: &Path,
            runner: &dyn dx_process::Runner,
            package: &str,
        ) -> (i32, String) {
            let target = DepTarget {
                set: UpdateSet::Pins,
                package: package.to_owned(),
                manifest: None,
                configured: None,
            };
            let invocation =
                args::parse(&cli::strings(&["update", "pins:php", "9.9.9", "--apply"]))
                    .expect("parse");
            let mut err = Vec::new();
            let io = EditIo {
                workspace,
                runner,
                query_runner: &NoQuery,
                out: &mut Vec::new(),
                err: &mut err,
            };
            let exit = write_and_refresh(
                &edit(&target),
                &invocation,
                io,
                &[(
                    "pins.json".to_owned(),
                    "{\"version\": \"9.9.9\"}\n".to_owned(),
                )],
                false,
            );
            (exit, String::from_utf8(err).unwrap())
        }

        #[test]
        fn a_pins_bump_regenerates_files_from_the_new_pins() {
            let env = TestEnv::new("pins-regenerate");
            dx_test_scratch::write_file(&env.workspace, pins::GENERATED_BUILD, "");
            fs::write(
                env.workspace.join("pins.json"),
                "{\"version\": \"1.0.0\"}\n",
            )
            .unwrap();
            let runner = Regenerates {
                seen: RefCell::default(),
                code: 0,
            };
            assert_eq!(bump(&env.workspace, &runner, "php"), 0i32);
            let seen = runner.seen.borrow();
            let generators: Vec<_> = seen.iter().map(|run| generator_of(&run.0)).collect();
            assert_eq!(generators, [[pins::GENERATED_TARGET]]);
            assert_eq!(
                seen[0].0.first().map(String::as_str),
                dx_process::BazelHead::default()
                    .argv("run")
                    .first()
                    .map(String::as_str)
            );
            assert!(seen[0].0.contains(&"run".to_owned()), "{seen:?}");
            assert!(
                seen[0].1.contains("9.9.9"),
                "pins.json is written before regenerating"
            );
        }

        #[test]
        fn a_failing_generator_fails_the_pins_bump() {
            let env = TestEnv::new("pins-regenerate-fails");
            dx_test_scratch::write_file(&env.workspace, pins::GENERATED_BUILD, "");
            fs::write(env.workspace.join("pins.json"), "{}\n").unwrap();
            let runner = Regenerates {
                seen: RefCell::default(),
                code: 3,
            };
            assert_eq!(
                bump(&env.workspace, &runner, "php"),
                dx_process::operational_code()
            );
        }

        fn bump_quality_tool(code: i32) -> (i32, Vec<Vec<String>>) {
            let env = TestEnv::new("pins-quality-tool");
            dx_test_scratch::write_file(&env.workspace, pins::GENERATED_BUILD, "");
            fs::write(env.workspace.join("pins.json"), "{}\n").unwrap();
            dx_test_scratch::write_file(&env.workspace, pins::QUALITY_LOCK, "{}\n");
            let runner = Regenerates {
                seen: RefCell::default(),
                code,
            };
            let package = format!("{}#ruff", pins::QUALITY_FILE);
            let exit = bump(&env.workspace, &runner, &package);
            let runs = runner.seen.into_inner().into_iter();
            let generators = runs.map(|(command, _)| generator_of(&command));
            (exit, generators.collect())
        }

        #[test]
        fn a_quality_tool_bump_locks_that_tool_before_it_regenerates() {
            let lock = cli::strings(&[pins::QUALITY_LOCK_TARGET, "--", "--tool", "ruff"]);
            let generated = cli::strings(&[pins::GENERATED_TARGET]);
            assert_eq!(bump_quality_tool(0), (0i32, vec![lock, generated]));
        }

        #[test]
        fn a_quality_tool_that_does_not_lock_fails_the_bump_before_it_regenerates() {
            let (exit, runs) = bump_quality_tool(3);
            assert_eq!(exit, dx_process::operational_code());
            assert_eq!(runs.len(), 1, "{runs:?}");
        }

        struct LocksThenFails;

        impl dx_process::Runner for LocksThenFails {
            fn run(
                &self,
                argv: &[String],
                cwd: &Path,
                _env: &[(&str, &str)],
            ) -> io::Result<dx_process::ChildStatus> {
                let locks = argv.iter().any(|arg| arg == pins::QUALITY_LOCK_TARGET);
                if locks {
                    fs::write(cwd.join(pins::QUALITY_LOCK), "new lock\n")?;
                }
                Ok(dx_process::ChildStatus::exited(i32::from(!locks)))
            }
        }

        #[test]
        fn a_failed_bump_puts_the_pins_and_the_lock_back() {
            let env = TestEnv::new("pins-rollback");
            let lock = env.workspace.join(pins::QUALITY_LOCK);
            let manifest = env.workspace.join("pins.json");
            fs::create_dir_all(lock.parent().unwrap()).unwrap();
            dx_test_scratch::write_file(&env.workspace, pins::GENERATED_BUILD, "");
            fs::write(&lock, "old lock\n").unwrap();
            fs::write(&manifest, "{}\n").unwrap();
            let package = format!("{}#ruff", pins::QUALITY_FILE);
            let lock_fails = Regenerates {
                seen: RefCell::default(),
                code: 3,
            };
            let failing: [(&dyn dx_process::Runner, &str); 2] = [
                (&lock_fails, "; pins.json (restored)"),
                (
                    &LocksThenFails,
                    "; core/quality/artifacts/tools.lock.json, pins.json (restored)",
                ),
            ];
            for (runner, restored) in failing {
                let (exit, err) = bump_with_errors(&env.workspace, runner, &package);
                assert_eq!(exit, dx_process::operational_code());
                assert!(err.contains(restored), "{err}");
                assert!(!err.contains("kept"), "{err}");
                assert_eq!(fs::read_to_string(&manifest).unwrap(), "{}\n");
                assert_eq!(fs::read_to_string(&lock).unwrap(), "old lock\n");
            }
        }

        #[cfg(unix)]
        #[test]
        fn a_generated_build_file_dx_cannot_read_fails_the_bump() {
            use std::os::unix::fs::symlink;
            let env = TestEnv::new("pins-generated-loop");
            dx_test_scratch::write_file(&env.workspace, "pins.json", "{}\n");
            let link = env.workspace.join(pins::GENERATED_BUILD);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            symlink(link.file_name().unwrap(), &link).unwrap();
            let (exit, err) = bump_with_errors(&env.workspace, &ExitZero, "php");
            assert_ne!(exit, 0i32);
            let named = format!("cannot read {}: ", pins::GENERATED_BUILD);
            assert!(err.contains(&named), "{err}");
            let kept = fs::read_to_string(env.workspace.join("pins.json")).unwrap();
            assert_eq!(kept, "{}\n");
        }

        #[test]
        fn a_generator_that_cannot_start_exits_by_cause() {
            for (kind, expected) in LAUNCH_ERRORS {
                let env = TestEnv::new("pins-regenerate-cannot-start");
                dx_test_scratch::write_file(&env.workspace, pins::GENERATED_BUILD, "");
                dx_test_scratch::write_file(&env.workspace, "pins.json", "{}\n");
                assert_eq!(
                    bump(&env.workspace, &CannotStart(kind), "php"),
                    expected,
                    "{kind:?}"
                );
            }
        }

        #[cfg(unix)]
        #[test]
        fn a_manifest_dx_cannot_write_exits_by_cause() {
            use std::os::unix::fs::{PermissionsExt as _, symlink};
            dx_test_scratch::obey_permissions();
            let env = TestEnv::new("pins-read-only");
            dx_test_scratch::write_file(&env.workspace, "pins.json", "{}\n");
            let mode = |bits| fs::set_permissions(&env.workspace, fs::Permissions::from_mode(bits));
            mode(0o555).unwrap();
            let code = bump(&env.workspace, &ExitZero, "php");
            mode(0o755).unwrap();
            assert_eq!(code, dx_error::EXIT_INFRA);

            let outside = TestEnv::new("pins-outside");
            symlink(
                env.workspace.join("pins.json"),
                outside.workspace.join("pins.json"),
            )
            .unwrap();
            assert_eq!(
                bump(&outside.workspace, &ExitZero, "php"),
                dx_error::EXIT_FAILURE
            );
        }

        #[test]
        fn a_workspace_without_generated_files_regenerates_nothing() {
            let env = TestEnv::new("pins-no-generated");
            fs::write(env.workspace.join("pins.json"), "{}\n").unwrap();
            let runner = Regenerates {
                seen: RefCell::default(),
                code: 0,
            };
            assert_eq!(bump(&env.workspace, &runner, "php"), 0i32);
            assert!(runner.seen.borrow().is_empty());
        }
    }
    use super::*;
    use crate::test_env::{ExitZero, NoQuery, TestEnv};
    use dx_plan::args;
    use dx_testing::cli;
    use dx_update::edit::ConfiguredSet;
    use std::io::ErrorKind;

    const VERB: EditVerb = EditVerb {
        command: "update",
        noun: "widen",
        notice_code: NoticeCode::UpdateWidened,
        failure_code: ErrorCode::UpdateWidenFailed,
        noop_note: "pinned module lock; no-op success",
        whole_set: false,
    };

    fn json_invocation() -> Invocation {
        args::parse(&cli::strings(&[
            "update",
            "cargo:anyhow",
            "1.2.3",
            "--output=json",
        ]))
        .expect("parse")
    }

    fn target() -> DepTarget {
        DepTarget {
            set: UpdateSet::Cargo,
            package: "anyhow".to_owned(),
            manifest: None,
            configured: None,
        }
    }

    fn edit(target: &DepTarget) -> DepEdit<'_> {
        DepEdit {
            digest_sources: DigestSources::default(),
            verb: &VERB,
            target,
            pin: None,
            selector: "cargo:anyhow",
            edited: "widened cargo:anyhow to 1.2.3 in the manifest".to_owned(),
            kept: "widen kept in the manifest".to_owned(),
        }
    }

    fn unreadable_module() -> TestEnv {
        let env = TestEnv::new("dep-edit-unreadable-module");
        std::fs::create_dir_all(env.workspace.join("MODULE.bazel")).unwrap();
        env
    }

    fn configured(kind: ConfiguredKind) -> DepTarget {
        DepTarget {
            configured: Some(ConfiguredSet {
                kind,
                manifests: vec!["Cargo.toml".to_owned()],
                name: "crates".to_owned(),
                repository: None,
            }),
            ..target()
        }
    }

    #[test]
    fn preflight_reports_a_module_file_it_cannot_read() {
        let env = unreadable_module();
        for kind in [
            ConfiguredKind::Cargo,
            ConfiguredKind::Maven,
            ConfiguredKind::Go,
        ] {
            let mut out = Vec::new();
            let result = preflight(
                &VERB,
                &json_invocation(),
                &mut out,
                &mut Vec::new(),
                &env.workspace,
                &configured(kind),
                "cargo:anyhow",
            );
            let said = String::from_utf8(out).unwrap();
            assert_eq!(result, Err(dx_error::EXIT_INFRA), "{said}");
            assert!(said.contains("could not read MODULE.bazel"), "{said}");
            assert!(said.contains("no widen performed"), "{said}");
        }
    }

    #[test]
    fn a_refresh_stops_before_it_runs_when_the_module_file_is_unreadable() {
        let env = unreadable_module();
        let target = configured(ConfiguredKind::Cargo);
        let mut out = Vec::new();
        let io = EditIo {
            workspace: &env.workspace,
            runner: &ExitZero,
            query_runner: &NoQuery,
            out: &mut out,
            err: &mut Vec::new(),
        };
        let plan = RefreshPlan::Backend(BackendPlan::Noop);
        let code = run_refresh(
            &edit(&target),
            &json_invocation(),
            io,
            "Cargo.toml",
            "crates",
            plan,
            false,
        );
        let said = String::from_utf8(out).unwrap();
        assert_eq!(code, dx_error::EXIT_INFRA, "{said}");
        assert!(said.contains("could not read MODULE.bazel"), "{said}");
    }

    #[test]
    fn a_plan_tells_an_unreadable_module_file_from_a_missing_set() {
        let plan = |env: &TestEnv| {
            let target = configured(ConfiguredKind::Cargo);
            let (_, planned) =
                refresh_plan(&env.workspace, &json_invocation(), &target, None).unwrap();
            planned.err().unwrap()
        };
        let unread = plan(&unreadable_module());
        assert!(matches!(unread, BackendError::Read { .. }), "{unread}");
        let gone = plan(&TestEnv::new("dep-edit-no-module"));
        assert!(matches!(gone, BackendError::Unsupported { .. }), "{gone}");
    }

    #[test]
    fn an_unknown_set_names_the_module_file_dx_cannot_read() {
        let said = unknown_set_error(&unreadable_module().workspace, "crates");
        assert!(said.contains("could not read MODULE.bazel"), "{said}");
    }

    #[test]
    fn an_unwired_set_says_what_its_folder_is_missing() {
        let env = TestEnv::new("dep-edit-unwired-go");
        std::fs::write(
            env.workspace.join("MODULE.bazel"),
            "module(name = \"app\")\n",
        )
        .unwrap();
        std::fs::write(
            env.workspace.join("go.mod"),
            "module app\n\nrequire example.com/a v1.0.0\n",
        )
        .unwrap();
        let said = unknown_set_error(&env.workspace, "go");
        assert!(
            said.contains("go.sum is missing. `dx generate --apply` writes it"),
            "{said}"
        );
        let other = unknown_set_error(&env.workspace, "maven");
        assert!(!other.contains("go.sum"), "{other}");
        assert!(
            other.contains("create gradle/libs.versions.toml"),
            "{other}"
        );
    }

    #[test]
    fn a_set_named_by_its_hub_says_how_to_wire_it() {
        let env = TestEnv::new("dep-edit-unwired-pypi");
        std::fs::write(
            env.workspace.join("MODULE.bazel"),
            "module(name = \"app\")\n",
        )
        .unwrap();
        std::fs::write(
            env.workspace.join("pyproject.toml"),
            "[project]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let said = unknown_set_error(&env.workspace, "pypi");
        assert!(said.contains("`dx generate --apply`"), "{said}");
        let absent = unknown_set_error(&env.workspace, "crates");
        assert!(absent.contains("create Cargo.toml"), "{absent}");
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
            ErrorCode::UpdateFailed,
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
        assert_eq!(events[1]["code"], ErrorCode::InvalidResult.name());
    }

    #[test]
    fn refresh_failed_returns_the_stdout_code_when_stdout_breaks() {
        let target = target();
        let mut err = Vec::new();
        let code = refresh_failed(
            &edit(&target),
            &json_invocation(),
            &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
            &mut err,
            "manifest",
            ErrorCode::UpdateFailed,
            &DxError::failure("failed to refresh cargo:anyhow"),
        );
        assert_eq!(code, dx_process::broken_pipe_code());
    }
}
