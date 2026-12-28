use super::dep_edit::{self, ConfiguredTarget, EditIo, EditVerb};
use super::update_outdated::registry_fetch;
use super::update_prune::removal;
use super::update_registries::{Registries, manifest_for};
use core::slice;
use dx_depcheck::Removal;
use dx_ecosystems::{Language, UpdateSet};
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, Location};
use dx_exec_core::common::{Env, Failure, emit_built, pre_exec, report_dx_error, report_failure};
use dx_output::{OutputMode, command_started};
use dx_path_resolve::workspace;
use dx_plan::args::{Command, Invocation};
use dx_update::edit::{AddError, AddRequest, DepTarget, EditError, UpdateRequest};
use dx_update::pins::DigestSources;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

const ADD_VERB: EditVerb = EditVerb {
    command: "add",
    noun: "add",
    notice_code: NoticeCode::AddDeclared,
    failure_code: ErrorCode::PackageEditFailed,
    noop_note: "pinned module lock; no-op success; the sum file is not refreshed",
    whole_set: false,
};

const REMOVE_VERB: EditVerb = EditVerb {
    command: "remove",
    noun: "remove",
    notice_code: NoticeCode::RemoveDeclared,
    failure_code: ErrorCode::PackageEditFailed,
    noop_note: "pinned module lock; no-op success",
    whole_set: true,
};

const UNDECLARED_ID: &str = "00000000-0000-0000-0000-000000000000";

const UNDECLARED_VERSION: &str = "0.0.0";

const UNDECLARED_DIGEST: &str =
    "sha256:0000000000000000000000000000000000000000000000000000000000000000";

fn undeclared_version(set: &str) -> &'static str {
    if set == UpdateSet::Containers.name() {
        UNDECLARED_DIGEST
    } else {
        UNDECLARED_VERSION
    }
}

struct Planned {
    edited: String,
    manifests: Vec<(String, String)>,
    pending: String,
    pin: Option<dep_edit::ModulePin>,
    target: DepTarget,
}

struct Refusal {
    code: ErrorCode,
    error: DxError,
}

impl From<DxError> for Refusal {
    fn from(error: DxError) -> Self {
        Self {
            code: ErrorCode::PackageEditFailed,
            error,
        }
    }
}

pub(crate) fn execute_package_edit(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        out,
        err,
        ..
    } = env;
    let Some((selector, rest)) = invocation.targets.split_first() else {
        return pre_exec(
            invocation.output,
            out,
            err,
            "name one package as <set:package>",
        );
    };
    let version = rest.first().map(String::as_str);
    let adds = invocation.command == Command::Add;
    let verb = if adds { &ADD_VERB } else { &REMOVE_VERB };
    let set = match dep_edit::configured_set(verb, invocation, out, err, workspace, true) {
        Ok(set) => set,
        Err(exit) => return exit,
    };
    let target = match target_of(workspace, selector, version, set.as_ref()) {
        Ok(target) => target,
        Err(message) => return pre_exec(invocation.output, out, err, &message),
    };
    let mode = if invocation.applies() {
        "default"
    } else {
        "check"
    };
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_built(out, command_started(invocation.command.name(), mode))
    {
        return exit;
    }
    if invocation.applies()
        && let Err(exit) =
            dep_edit::preflight(verb, invocation, out, err, workspace, &target, selector)
    {
        return exit;
    }
    let planned = if adds {
        plan_add(
            invocation,
            workspace,
            selector,
            version,
            target,
            set.as_ref(),
        )
    } else {
        plan_remove(workspace, selector, target, set.as_ref()).map_err(Refusal::from)
    };
    let done = match planned {
        Ok(done) => done,
        Err(Refusal { code, error }) => {
            return report_dx_error(invocation.output, out, err, code, &error);
        }
    };
    if !invocation.applies() {
        return report_failure(
            invocation.output,
            out,
            err,
            &Failure::new(
                ErrorCode::PackageEditFailed,
                &done.pending,
                dx_process::operational_code(),
            )
            .with_next(format!("run `{}`.", apply_command(invocation))),
        );
    }
    let manifest = names(&done.manifests);
    let edit = dep_edit::DepEdit {
        digest_sources: DigestSources::default(),
        verb,
        target: &done.target,
        pin: done.pin,
        selector,
        edited: done.edited,
        kept: dep_edit::kept_note(verb, &manifest, &done.target),
    };
    dep_edit::write_and_refresh(
        &edit,
        invocation,
        EditIo {
            err,
            out,
            query_runner,
            runner,
            workspace,
        },
        &done.manifests,
        invocation.chatty(),
    )
}

fn apply_command(invocation: &Invocation) -> String {
    let group = invocation
        .group
        .as_ref()
        .map_or_else(String::new, |group| format!(" --group={group}"));
    format!(
        "dx {} {}{group} --apply",
        invocation.command.name(),
        invocation.targets.join(" ")
    )
}

fn names(manifests: &[(String, String)]) -> String {
    manifests
        .iter()
        .map(|entry| {
            let (ref manifest, _) = *entry;
            manifest.as_str()
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn target_of(
    workspace: &Path,
    selector: &str,
    version: Option<&str>,
    set: Option<&ConfiguredTarget>,
) -> Result<DepTarget, String> {
    if let Some(found) = set {
        return DepTarget::for_set(
            found.kind,
            &found.name,
            &found.manifests,
            found.repository.as_deref(),
            selector,
        )
        .map_err(|error| error.to_string());
    }
    let head = selector.split_once(':').map_or(selector, |(head, _)| head);
    if head.is_empty() || !UpdateSet::builtin_names().contains(&head) {
        return Err(dep_edit::unknown_set_error(workspace, head));
    }
    UpdateRequest::parse(
        selector,
        version.unwrap_or_else(|| undeclared_version(head)),
    )
    .map(|request| request.target())
    .map_err(|error| error.to_string())
}

fn plan_add(
    invocation: &Invocation,
    workspace: &Path,
    selector: &str,
    version: Option<&str>,
    target: DepTarget,
    set: Option<&ConfiguredTarget>,
) -> Result<Planned, Refusal> {
    if version.is_none() && target.set == UpdateSet::Containers {
        let reason = format!("give a digest: `dx add {selector} sha256:<digest>`");
        return Err(failed("add", selector, &reason).into());
    }
    let group = invocation.group.as_deref().unwrap_or_default();
    let nearest = set.and_then(|found| manifest_for(&found.manifests, &invocation.folder));
    let request_for = |wanted: &str, id: &str| -> Result<AddRequest, DxError> {
        let built: Result<UpdateRequest, EditError> = match (set, nearest) {
            (Some(found), Some(manifest)) => UpdateRequest::parse_configured_set(
                found.kind,
                &found.name,
                slice::from_ref(manifest),
                found.repository.as_deref(),
                selector,
                wanted,
            ),
            (None | Some(_), None) | (None, Some(_)) => UpdateRequest::parse(selector, wanted),
        };
        built
            .map(|request| {
                AddRequest::from_request(&request)
                    .in_group(group)
                    .identified(id)
            })
            .map_err(|error| failed("add", selector, &error.to_string()))
    };
    let probe = request_for(
        version.unwrap_or_else(|| undeclared_version(target.set.name())),
        UNDECLARED_ID,
    )?;
    let manifest = probe.target_manifest().to_owned();
    let text = read_manifest(workspace, "add", selector, &manifest)?;
    let probed = insert(&probe, &text)?;
    let needs_id = probe.set() == UpdateSet::Julia;
    let (inserted, wanted) = if version.is_some() && !needs_id {
        (probed, probe.version.display())
    } else if invocation.offline {
        return Err(offline(selector, version.is_some()));
    } else {
        let fetch = registry_fetch(workspace, &invocation.bazel_head());
        let registries = Registries {
            fetch: &fetch,
            startup: &invocation.bazel_startup_options,
            workspace,
        };
        let resolved = set.map(|found| &found.resolved);
        let wanted = match (version, resolved) {
            (Some(given), _) => given.to_owned(),
            (None, Some(found)) => registries.newest(found, &target.package)?,
            (None, None) => {
                return Err(failed(
                    "add",
                    selector,
                    &format!("give a version: `dx add {selector} <version>`"),
                )
                .into());
            }
        };
        let id = if needs_id {
            registries.uuid(resolved, &target.package)?
        } else {
            String::new()
        };
        (insert(&request_for(&wanted, &id)?, &text)?, wanted)
    };
    Ok(Planned {
        pin: dep_edit::ModulePin::of(&target, &wanted),
        edited: format!("added {selector} at {wanted} to {manifest}"),
        pending: format!("add pending: {selector} {wanted} is not declared in {manifest}"),
        manifests: vec![(manifest, inserted)],
        target,
    })
}

fn offline(selector: &str, has_version: bool) -> Refusal {
    let reason = if has_version {
        format!("cannot look up the UUID of {selector} without network: leave out --offline")
    } else {
        format!(
            "cannot look up the latest version of {selector} without network: give one, such as `dx add {selector} 1.2.3`, or leave out --offline"
        )
    };
    Refusal {
        code: ErrorCode::OfflineRequired,
        error: DxError::failure(reason),
    }
}

fn insert(request: &AddRequest, text: &str) -> Result<String, DxError> {
    request.plan_insert(text).map_err(|error| match error {
        declared @ AddError::Declared { .. } => DxError::failure(declared.to_string()),
        other @ (AddError::UnsupportedSet { .. }
        | AddError::UnsupportedManifest { .. }
        | AddError::Update(_)) => failed("add", &request.selector, &other.to_string()),
    })
}

fn plan_remove(
    workspace: &Path,
    selector: &str,
    target: DepTarget,
    set: Option<&ConfiguredTarget>,
) -> Result<Planned, DxError> {
    let found = set.ok_or_else(|| {
        let reason = if selector.starts_with("bazel:") {
            "no dependency set in MODULE.bazel owns it; delete its `bazel_dep` line from MODULE.bazel by hand"
        } else {
            "no dependency set in MODULE.bazel owns it"
        };
        failed("remove", selector, reason)
    })?;
    let mut manifests = Vec::new();
    for manifest in &found.manifests {
        let text = read_manifest(workspace, "remove", selector, manifest)?;
        if let Some(left) = without(workspace, selector, &target, found, manifest, &text)? {
            manifests.push((manifest.clone(), left));
        }
    }
    if manifests.is_empty() {
        return Err(failed(
            "remove",
            selector,
            &format!("{} does not declare it", found.manifests.join(", ")),
        ));
    }
    let changed = names(&manifests);
    Ok(Planned {
        pin: None,
        edited: format!("removed {selector} from {changed}"),
        pending: format!("remove pending: {selector} is declared in {changed}"),
        manifests,
        target,
    })
}

fn without(
    workspace: &Path,
    selector: &str,
    target: &DepTarget,
    set: &ConfiguredTarget,
    manifest: &str,
    text: &str,
) -> Result<Option<String>, DxError> {
    if let Some(format) = target.format() {
        let located = |error: dx_manifest::Error| {
            failed("remove", selector, &format!("{manifest}: {error}"))
                .with_location(Some(Location::new(manifest).with_line(error.line)))
        };
        if !format.declares(text, &target.package).map_err(located)? {
            return Ok(None);
        }
        return format
            .remove(text, &target.package)
            .map(Some)
            .map_err(located);
    }
    let by_hand = || {
        failed(
            "remove",
            selector,
            &format!(
                "dx cannot edit it out of {manifest}; remove it there by hand, then run `dx update --apply {}`",
                set.name
            ),
        )
    };
    let language = Language::of_ecosystem(set.resolved.ecosystem).ok_or_else(by_hand)?;
    match removal(&workspace.join(manifest), text, &target.package, language) {
        Removal::Absent => Ok(None),
        Removal::Refused => Err(by_hand()),
        Removal::Removed(left) => Ok(Some(left)),
    }
}

fn failed(verb: &str, selector: &str, reason: &str) -> DxError {
    DxError::failure(format!("failed to {verb} {selector}: {reason}"))
}

fn read_manifest(
    workspace: &Path,
    verb: &str,
    selector: &str,
    manifest: &str,
) -> Result<String, DxError> {
    let bytes = workspace::resolve_in_workspace(workspace, manifest)
        .and_then(fs::read)
        .map_err(|error| {
            if error.kind() == ErrorKind::InvalidInput {
                failed(verb, selector, &format!("{manifest} leaves the workspace"))
            } else {
                DxError::from_io(
                    format!("failed to {verb} {selector}: cannot read {manifest}: {error}"),
                    &error,
                )
            }
        })?;
    String::from_utf8(bytes).map_err(|error| {
        tracing::info!(%error, "manifest is not valid UTF-8");
        failed(verb, selector, &format!("{manifest} is not valid UTF-8"))
    })
}
