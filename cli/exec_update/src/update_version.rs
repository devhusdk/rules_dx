use super::dep_edit;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::UpdateSet;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, ErrorKind, Location};
use dx_exec_core::common::{
    Env, Failure, check_stdout_write, emit_built, emit_event, offline_summary, pre_exec,
    report_dx_error, report_failure,
};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started, notice_event,
};
use dx_path_resolve::workspace;
use dx_plan::args::Invocation;
use dx_update::discover::Fetch;
use dx_update::discover::github;
use dx_update::edit::EditError;
use dx_update::edit::EditPlanOutcome;
use dx_update::edit::UpdateRequest;
use dx_update::edit::WidenVersion;
use dx_update::edit::gha;
pub use dx_update::edit::gha::COMMIT_JSON_ENV;
use dx_update::pins;
use std::fs;
use std::io::Write;
use std::path::Path;

const EDIT_VERB: dep_edit::EditVerb = dep_edit::EditVerb {
    command: "update",
    noun: "widen",
    notice_code: NoticeCode::UpdateWidened,
    failure_code: ErrorCode::UpdateWidenFailed,
    noop_note: "pinned module lock; no-op success",
    whole_set: false,
};

enum WidenFailure {
    Failed(DxError),
    Missing(String),
}

impl From<DxError> for WidenFailure {
    fn from(error: DxError) -> Self {
        Self::Failed(error)
    }
}

pub(crate) fn execute_update_version(invocation: &Invocation, env: Env<'_>) -> i32 {
    debug_assert!(
        invocation.edits_version(),
        "update dispatch guards commands"
    );
    let Env {
        workspace,
        runner,
        query_runner,
        out,
        err,
        edit_commit_json,
        ..
    } = env;
    let [ref selector, ref version] = *invocation.targets.as_slice() else {
        return pre_exec(
            invocation.output,
            out,
            err,
            "update needs exactly <selector> <version>",
        );
    };
    let request = match build_request(
        invocation,
        out,
        err,
        workspace,
        edit_commit_json,
        (selector, version),
    ) {
        Ok(request) => request,
        Err(exit) => return exit,
    };
    let request_summary = match request.summary() {
        Ok(summary) => summary,
        Err(error) => return pre_exec(invocation.output, out, err, &error.to_string()),
    };
    let summary = offline_summary(request_summary, invocation.offline);
    let verbose = invocation.chatty();
    if !invocation.applies() {
        return check_edit(
            invocation,
            dep_edit::EditIo {
                err,
                out,
                query_runner,
                runner,
                workspace,
            },
            &request,
            verbose,
        );
    }
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_built(out, command_started(invocation.command.name(), "default")) {
            return exit;
        }
    } else if verbose && let Err(exit) = check_stdout_write(writeln!(out, "{summary}")) {
        return exit;
    }
    widen(
        invocation,
        dep_edit::EditIo {
            err,
            out,
            query_runner,
            runner,
            workspace,
        },
        &request,
        verbose,
    )
}

fn widen(
    invocation: &Invocation,
    io: dep_edit::EditIo<'_>,
    request: &UpdateRequest,
    verbose: bool,
) -> i32 {
    let dep_edit::EditIo {
        workspace,
        runner,
        query_runner,
        out,
        err,
    } = io;
    let planned = match plan_widens(request, workspace) {
        Ok(planned) => planned,
        Err(WidenFailure::Missing(message)) => {
            return report_missing(invocation, out, err, request, &message);
        }
        Err(WidenFailure::Failed(error)) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::UpdateWidenFailed,
                &error,
            );
        }
    };
    if planned.iter().all(|changed_row| {
        let (_, _, ref changed) = *changed_row;
        !changed
    }) {
        if request.set() == UpdateSet::Pins {
            let pins_io = dep_edit::EditIo {
                err,
                out,
                query_runner,
                runner,
                workspace,
            };
            return finish_pins(invocation, pins_io, request, &planned, verbose);
        }
        return emit_update_no_change(invocation, out, request, &planned, verbose);
    }
    apply_widen(
        invocation,
        dep_edit::EditIo {
            err,
            out,
            query_runner,
            runner,
            workspace,
        },
        request,
        planned,
        verbose,
    )
}

fn finish_pins(
    invocation: &Invocation,
    io: dep_edit::EditIo<'_>,
    request: &UpdateRequest,
    planned: &[(String, String, bool)],
    verbose: bool,
) -> i32 {
    let dep_edit::EditIo {
        workspace,
        runner,
        out,
        err,
        ..
    } = io;
    let selector = request.selector();
    if let Err(exit) = dep_edit::preflight(
        &EDIT_VERB,
        invocation,
        out,
        err,
        workspace,
        &request.target(),
        selector,
    ) {
        return exit;
    }
    let manifest = joined_manifests(planned);
    let current = format!(
        "{selector} already at {} in {manifest}",
        request.version().display()
    );
    match dep_edit::regenerate_pins(
        runner,
        workspace,
        &invocation.bazel_head(),
        request.package(),
    ) {
        Ok(Some(sources)) => {
            let message = format!(
                "{current}; regenerated the files made from it{}",
                sources.note()
            );
            let notice = done_notice(request, manifest, NoticeCode::UpdateWidened, message);
            emit_done(invocation, out, &notice, verbose)
        }
        Ok(None) => emit_update_no_change(invocation, out, request, planned, verbose),
        Err(error) => report_dx_error(
            invocation.output,
            out,
            err,
            ErrorCode::UpdateWidenFailed,
            &error.reworded(format!(
                "{current}, but the files made from it are not current: {error}"
            )),
        ),
    }
}

fn lock_is_behind(request: &UpdateRequest, workspace: &Path) -> Result<bool, DxError> {
    let (pins::QUALITY_FILE, Some(tool)) = pins::split(request.package()) else {
        return Ok(false);
    };
    let path = pins::QUALITY_LOCK;
    let read = workspace::resolve_in_workspace(workspace, path).and_then(fs::read_to_string);
    let Some(lock) = if_exists(read).map_err(|error| {
        DxError::from_io(
            format!("cannot read {path}: {error}; make it readable and run the command again"),
            &error,
        )
        .with_location(Some(Location::new(path)))
    })?
    else {
        return Ok(true);
    };
    Ok(!pins::lock_holds(
        &lock,
        tool,
        &request.version().display(),
    )?)
}

fn apply_widen(
    invocation: &Invocation,
    io: dep_edit::EditIo<'_>,
    request: &UpdateRequest,
    planned: Vec<(String, String, bool)>,
    verbose: bool,
) -> i32 {
    let dep_edit::EditIo {
        workspace,
        runner,
        query_runner,
        out,
        err,
    } = io;
    let target = request.target();
    if let Err(exit) = dep_edit::preflight(
        &EDIT_VERB,
        invocation,
        out,
        err,
        workspace,
        &target,
        request.selector(),
    ) {
        return exit;
    }
    let changed: Vec<(String, String)> = planned
        .into_iter()
        .filter(|changed_row| {
            let (_, _, ref changed) = *changed_row;
            *changed
        })
        .map(|(manifest, text, _)| (manifest, text))
        .collect();
    let manifest = changed
        .iter()
        .map(|manifest_row| {
            let (ref manifest, _) = *manifest_row;
            manifest.as_str()
        })
        .collect::<Vec<_>>()
        .join(", ");
    let edit = dep_edit::DepEdit {
        digest_sources: request.digest_sources(),
        verb: &EDIT_VERB,
        target: &target,
        selector: request.selector(),
        edited: format!(
            "widened {} to {} in {manifest}",
            request.selector(),
            request.version().display()
        ),
        kept: dep_edit::kept_note(&EDIT_VERB, &manifest, &target),
    };
    let io_inner = dep_edit::EditIo {
        err,
        out,
        query_runner,
        runner,
        workspace,
    };
    dep_edit::write_and_refresh(&edit, invocation, io_inner, &changed, verbose)
}

fn build_request(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
    edit_commit_json: Option<&str>,
    (selector, version): (&String, &String),
) -> Result<UpdateRequest, i32> {
    let request = match configured_request(invocation, out, err, workspace) {
        Ok(Some(request)) => request,
        Ok(None) => {
            let head = selector
                .split_once(':')
                .map_or(selector.as_str(), |(handle, _)| handle);
            if !head.is_empty()
                && !version.is_empty()
                && !UpdateSet::builtin_names().contains(&head)
            {
                let message = dep_edit::unknown_set_error(workspace, head);
                return Err(pre_exec(invocation.output, out, err, &message));
            }
            match UpdateRequest::parse(selector, version) {
                Ok(request) => request,
                Err(error) => {
                    return Err(pre_exec(invocation.output, out, err, &error.to_string()));
                }
            }
        }
        Err(exit) => return Err(exit),
    };
    let head = invocation.bazel_head();
    let lazy_fetch = |url: &str| super::update_outdated::registry_fetch(workspace, &head).get(url);
    let request_3 = match resolve_gha_tag_request(
        &request,
        edit_commit_json,
        invocation.offline,
        &lazy_fetch,
    ) {
        Ok(request_2) => request_2,
        Err((code, error)) => {
            return Err(report_dx_error(invocation.output, out, err, code, &error));
        }
    };
    let request_inner = match resolve_pins_request(&request_3, workspace, &head, invocation.offline)
    {
        Ok(request_next) => request_next,
        Err((code, error)) => {
            return Err(report_dx_error(invocation.output, out, err, code, &error));
        }
    };
    Ok(request_inner)
}

fn configured_request(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    workspace: &Path,
) -> Result<Option<UpdateRequest>, i32> {
    let Some(configured) =
        dep_edit::configured_set(&EDIT_VERB, invocation, out, err, workspace, true)?
    else {
        return Ok(None);
    };
    let [ref selector, ref version] = *invocation.targets.as_slice() else {
        return Ok(None);
    };
    UpdateRequest::parse_configured_set(
        configured.kind,
        &configured.name,
        &configured.manifests,
        configured.repository.as_deref(),
        selector,
        version,
    )
    .map(Some)
    .map_err(|error| pre_exec(invocation.output, out, err, &error.to_string()))
}

fn check_edit(
    invocation: &Invocation,
    io: dep_edit::EditIo<'_>,
    request: &UpdateRequest,
    verbose: bool,
) -> i32 {
    let dep_edit::EditIo {
        workspace,
        out,
        err,
        ..
    } = io;
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_built(out, command_started(invocation.command.name(), "check"))
    {
        return exit;
    }
    let planned = match plan_widens(request, workspace) {
        Ok(planned) => planned,
        Err(WidenFailure::Missing(message)) => {
            return report_missing(invocation, out, err, request, &message);
        }
        Err(WidenFailure::Failed(error)) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::UpdateWidenFailed,
                &error,
            );
        }
    };
    let drifted = drifted_manifests(&planned, workspace);
    let manifest = joined_manifests(&planned);
    let version = request.version().display();
    if drifted.is_empty() {
        if planned.iter().all(|changed_row| {
            let (_, _, ref changed) = *changed_row;
            !changed
        }) {
            let behind = match lock_is_behind(request, workspace) {
                Ok(behind) => behind,
                Err(error) => {
                    return report_dx_error(
                        invocation.output,
                        out,
                        err,
                        ErrorCode::UpdateWidenFailed,
                        &error,
                    );
                }
            };
            if behind {
                let message = format!(
                    "update drift: {} is at {version} in {manifest}, but not in {}",
                    request.selector(),
                    pins::QUALITY_LOCK
                );
                return report_pending(
                    invocation,
                    out,
                    err,
                    &message,
                    request.selector(),
                    &version,
                );
            }
            return emit_update_no_change(invocation, out, request, &planned, verbose);
        }
        let message = format!(
            "update {} to {version} current in {manifest}",
            request.selector()
        );
        let notice = done_notice(request, manifest, NoticeCode::UpdateWidened, message);
        return emit_done(invocation, out, &notice, verbose);
    }
    let message = format!(
        "update drift: {} needs widening to {version} in {}",
        request.selector(),
        drifted.join(", ")
    );
    report_pending(invocation, out, err, &message, request.selector(), &version)
}

fn report_missing(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    request: &UpdateRequest,
    message: &str,
) -> i32 {
    let failure = Failure::new(
        ErrorCode::UpdateWidenFailed,
        message,
        dx_process::operational_code(),
    );
    report_failure(
        invocation.output,
        out,
        err,
        &if request.set() == UpdateSet::GithubActions {
            failure
        } else {
            failure.with_next(format!(
                "run `dx add {} {} --apply`.",
                request.selector(),
                request.version().display()
            ))
        },
    )
}

fn report_pending(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    message: &str,
    selector: &str,
    version: &str,
) -> i32 {
    report_failure(
        invocation.output,
        out,
        err,
        &Failure::new(
            ErrorCode::UpdateWidenFailed,
            message,
            dx_process::operational_code(),
        )
        .with_next(format!("run `dx update {selector} {version} --apply`.")),
    )
}

fn drifted_manifests(planned: &[(String, String, bool)], workspace: &Path) -> Vec<String> {
    let mut drifted: Vec<String> = Vec::new();
    for manifest_row in planned {
        let (ref manifest, ref widened, _) = *manifest_row;
        let current = workspace::resolve_in_workspace(workspace, manifest)
            .and_then(fs::read)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok());
        if current.as_deref() != Some(widened.as_str()) {
            drifted.push(manifest.clone());
        }
    }
    drifted
}

fn joined_manifests(planned: &[(String, String, bool)]) -> String {
    planned
        .iter()
        .map(|manifest_row| {
            let (ref manifest, _, _) = *manifest_row;
            manifest.as_str()
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn widen_targets(request: &UpdateRequest, workspace: &Path) -> Result<Vec<String>, DxError> {
    if let Some(manifests) = request.configured_manifests() {
        return Ok(manifests.to_vec());
    }
    if request.set() != UpdateSet::GithubActions {
        return Ok(vec![request.target_manifest().to_owned()]);
    }
    gha::list_workflows(workspace).map_err(|error| {
        DxError::from_io(
            format!(
                "failed to widen {}: cannot list {}",
                request.selector(),
                gha::WORKFLOW_DIR
            ),
            &error,
        )
    })
}

fn plan_widens(
    request: &UpdateRequest,
    workspace: &Path,
) -> Result<Vec<(String, String, bool)>, WidenFailure> {
    let mut planned = Vec::new();
    let targets = widen_targets(request, workspace)?;
    for manifest in &targets {
        let manifest_owned = manifest.clone();
        let place = || Some(Location::new(manifest.as_str()));
        let original = workspace::resolve_in_workspace(workspace, &manifest_owned)
            .and_then(fs::read)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::InvalidInput {
                    DxError::failure(format!(
                        "failed to widen {}: {manifest_owned} leaves the workspace",
                        request.selector()
                    ))
                } else {
                    DxError::from_io(
                        format!(
                            "failed to widen {}: cannot read {manifest_owned}",
                            request.selector()
                        ),
                        &error,
                    )
                }
                .with_location(place())
            })?;
        let text = String::from_utf8(original).map_err(|error| {
            tracing::info!(%error, "manifest is not valid UTF-8");
            DxError::failure(format!(
                "failed to widen {}: {manifest_owned} is not valid UTF-8",
                request.selector()
            ))
            .with_location(place())
        })?;
        match request.plan_edit_outcome(&manifest_owned, &text) {
            Ok(EditPlanOutcome::Changed(widened)) => {
                planned.push((manifest_owned, widened, true));
            }
            Ok(EditPlanOutcome::Unchanged) => {
                planned.push((manifest_owned, text, false));
            }
            Err(EditError::NotFound { .. }) if request.set().spans_manifests() => {}
            Err(error @ EditError::NotFound { .. }) => {
                return Err(WidenFailure::Missing(format!(
                    "failed to widen {}: {error}",
                    request.selector()
                )));
            }
            Err(error) => {
                return Err(DxError::failure(format!(
                    "failed to widen {}: {error}",
                    request.selector()
                ))
                .with_location(error.manifest().map(Location::new))
                .into());
            }
        }
    }
    if planned.is_empty() {
        let manifest = match request.configured_name() {
            Some(name) if request.set() == UpdateSet::Cargo => {
                format!("any manifest of set {name}")
            }
            _ => request.target_manifest().to_owned(),
        };
        return Err(WidenFailure::Missing(format!(
            "failed to widen {}: {}",
            request.selector(),
            EditError::NotFound {
                manifest,
                package: request.package().to_owned(),
            }
        )));
    }
    Ok(planned)
}

fn resolve_pins_request(
    request: &UpdateRequest,
    workspace: &Path,
    head: &dx_process::BazelHead,
    offline: bool,
) -> Result<UpdateRequest, (ErrorCode, DxError)> {
    let WidenVersion::Release(version) = request.version() else {
        return Ok(request.clone());
    };
    if request.set() != UpdateSet::Pins {
        return Ok(request.clone());
    }
    let failed = |kind: ErrorKind, reason: String| {
        (
            ErrorCode::UpdateWidenFailed,
            DxError::new(
                kind,
                format!("failed to widen {}: {reason}", request.selector()),
            ),
        )
    };
    if offline {
        return Err((
            ErrorCode::OfflineRequired,
            DxError::failure(format!(
                "failed to widen {}: hashing the downloads needs the network; drop --offline",
                request.selector()
            )),
        ));
    }
    let path = request.target_manifest();
    let text = workspace::resolve_in_workspace(workspace, path)
        .and_then(fs::read_to_string)
        .map_err(|error| {
            failed(
                ErrorKind::of_io(&error),
                format!("cannot read {path}: {error}"),
            )
        })?;
    let fetch = super::update_outdated::registry_fetch(workspace, head);
    let archive = pins::split(request.package()).1;
    let rewritten = pins::rewrite(path, &text, archive, version, &fetch)
        .map_err(|error| failed(error.kind(), format!("{error} (nothing widened)")))?;
    Ok(
        request.with_resolved_pins(rewritten.unwrap_or_else(|| pins::Rewritten {
            sources: pins::DigestSources::default(),
            text,
        })),
    )
}

fn resolve_gha_tag_request(
    request: &UpdateRequest,
    commit_json: Option<&str>,
    offline: bool,
    fetch: &dyn Fetch,
) -> Result<UpdateRequest, (ErrorCode, DxError)> {
    let WidenVersion::GitTag(tag) = request.version() else {
        return Ok(request.clone());
    };
    if request.set() != UpdateSet::GithubActions {
        return Ok(request.clone());
    }
    let failed = |kind: ErrorKind, reason: String| {
        (
            ErrorCode::UpdateWidenFailed,
            DxError::new(
                kind,
                format!("failed to widen {}: {reason}", request.selector()),
            ),
        )
    };
    let sha = if let Some(path) = commit_json {
        let text = fs::read_to_string(path).map_err(|error| {
            failed(ErrorKind::of_io(&error), format!(
                "cannot read {path} (nothing widened; unknown tags fail closed, never invent a SHA)"
            ))
        })?;
        gha::resolve_sha_from_commit_response(&text)
            .map_err(|error| failed(ErrorKind::Failure, error.to_string()))?
    } else if offline {
        return Err((
            ErrorCode::OfflineRequired,
            DxError::failure(format!(
                "failed to widen {}: resolving tag {tag} needs the network; drop --offline or pass a commit SHA",
                request.selector()
            )),
        ));
    } else {
        github::commit_sha(request.package(), tag, github::DEFAULT_BASE, fetch)
            .map_err(|reason| failed(reason.kind(), format!("{reason} (nothing widened)")))?
    };
    request
        .with_resolved_sha(&sha)
        .map_err(|error| failed(ErrorKind::Failure, error.to_string()))
}

fn emit_update_no_change(
    invocation: &Invocation,
    out: &mut dyn Write,
    request: &UpdateRequest,
    planned: &[(String, String, bool)],
    verbose: bool,
) -> i32 {
    let manifest = joined_manifests(planned);
    let message = format!(
        "{} already at {} in {manifest} (no-change; nothing widened)",
        request.selector(),
        request.version().display()
    );
    let notice = done_notice(request, manifest, NoticeCode::UpdateNoChange, message);
    emit_done(invocation, out, &notice, verbose)
}

fn done_notice(
    request: &UpdateRequest,
    manifest: String,
    code: NoticeCode,
    message: String,
) -> NoticeEvent {
    NoticeEvent {
        related_command: Some("update".to_owned()),
        scope: Some(vec![request.selector().to_owned()]),
        path: Some(manifest),
        ..NoticeEvent::info(code, message)
    }
}

fn emit_done(
    invocation: &Invocation,
    out: &mut dyn Write,
    notice: &NoticeEvent,
    verbose: bool,
) -> i32 {
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_built(out, notice_event(notice)) {
            return exit;
        }
        let finished = command_finished(
            0,
            &FinishedCounts {
                results_complete: Some(true),
                ..FinishedCounts::default()
            },
        );
        return emit_event(out, &finished).err().unwrap_or(0i32);
    }
    if verbose && let Err(exit) = check_stdout_write(writeln!(out, "{}", notice.message)) {
        return exit;
    }
    0
}

#[cfg(test)]
#[path = "update_version_tests.rs"]
mod tests;
