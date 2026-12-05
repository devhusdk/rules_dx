use super::dep_edit;
use dx_error::DxError;
use dx_exec_core::common::{
    CODE_ADD_DECLARED, CODE_UPDATE_WIDEN_FAILED, operational, report_dx_error,
};
use dx_path::workspace;
use dx_plan::args::Invocation;
use dx_plan::resolve::QueryRunner;
use dx_update::edit::AddError;
use dx_update::edit::AddRequest;
use dx_update::edit::UpdateRequest;
use dx_update::edit::UpdateSet;
use std::fs;
use std::io::ErrorKind;
use std::io::Write;
use std::path::Path;

const ADD_VERB: dep_edit::EditVerb = dep_edit::EditVerb {
    command: "update",
    noun: "add",
    notice_code: CODE_ADD_DECLARED,
    failure_code: CODE_UPDATE_WIDEN_FAILED,
    noop_note: "pinned module lock; no-op success; the sum file is not refreshed",
};

pub(super) struct Io<'input> {
    pub err: &'input mut dyn Write,
    pub out: &'input mut dyn Write,
    pub query_runner: &'input dyn QueryRunner,
    pub runner: &'input dyn dx_process::Runner,
    pub workspace: &'input Path,
}

pub(super) fn add_missing(
    invocation: &Invocation,
    io: Io<'_>,
    update: &UpdateRequest,
    missing: &str,
) -> i32 {
    let Io {
        workspace,
        runner,
        query_runner,
        out,
        err,
    } = io;
    if update.set == UpdateSet::GithubActions {
        return operational(invocation, out, err, CODE_UPDATE_WIDEN_FAILED, missing);
    }
    let request = AddRequest::from_request(update);
    let applies = invocation.applies();
    let verbose = invocation.chatty();
    if applies
        && let Err(exit) = dep_edit::preflight(
            &ADD_VERB,
            invocation,
            out,
            err,
            workspace,
            &request.target,
            &request.selector,
        )
    {
        return exit;
    }
    let manifest = request.target_manifest().to_owned();
    let inserted = match plan_insert(&request, workspace, &manifest) {
        Ok(inserted) => inserted,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                CODE_UPDATE_WIDEN_FAILED,
                &error,
            );
        }
    };
    if !applies {
        let message = format!(
            "update pending: {} {} is not declared in {manifest} (run `dx update {} {} --apply`)",
            request.selector,
            request.version.display(),
            request.selector,
            request.version.display(),
        );
        return operational(invocation, out, err, CODE_UPDATE_WIDEN_FAILED, &message);
    }
    let refresh = if request.target.configured.is_some() {
        request.target.refresh_command()
    } else {
        format!("dx update --apply {}", request.refresh_selector())
    };
    let edit = dep_edit::DepEdit {
        verb: &ADD_VERB,
        target: &request.target,
        selector: &request.selector,
        edited: format!(
            "added {} at {} to {manifest}",
            request.selector,
            request.version.display()
        ),
        kept: format!("add kept in {manifest}; run `{refresh}` to lock it"),
    };
    let io_next = dep_edit::EditIo {
        err,
        out,
        query_runner,
        runner,
        workspace,
    };
    dep_edit::write_and_refresh(&edit, invocation, io_next, &[(manifest, inserted)], verbose)
}

fn plan_insert(request: &AddRequest, workspace: &Path, manifest: &str) -> Result<String, DxError> {
    let original = workspace::resolve_in_workspace(workspace, manifest)
        .and_then(fs::read)
        .map_err(|error| {
            if error.kind() == ErrorKind::InvalidInput {
                DxError::failure(format!(
                    "failed to add {}: {manifest} leaves the workspace",
                    request.selector
                ))
            } else {
                DxError::from_io(
                    format!("failed to add {}: cannot read {manifest}", request.selector),
                    &error,
                )
            }
        })?;
    let text = String::from_utf8(original).map_err(|error| {
        tracing::info!(%error, "manifest is not valid UTF-8");
        DxError::failure(format!(
            "failed to add {}: {manifest} is not valid UTF-8",
            request.selector
        ))
    })?;
    request.plan_insert(&text).map_err(|error| match error {
        declared @ AddError::Declared {
            selector: _,
            manifest: _,
        } => DxError::failure(declared.to_string()),
        other @ (AddError::UnsupportedSet {
            selector: _,
            hint: _,
        }
        | AddError::UnsupportedManifest {
            manifest: _,
            reason: _,
        }
        | AddError::Update(_)) => {
            DxError::failure(format!("failed to add {}: {other}", request.selector))
        }
    })
}
