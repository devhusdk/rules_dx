use super::resolver::resolver;
use super::{BackendError, BackendPlan, CheckPlan, Path, Request, ResolvedSet, Selection, bazel};

fn resolver_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    check: bool,
) -> Result<Vec<String>, BackendError> {
    let dir = workspace.join(&set.dir);
    let dir_text = dir.to_string_lossy();
    let resolver = resolver(workspace, set)?;
    let mut args = vec![resolver.as_str(), "--", "--dir", &dir_text];
    if check {
        args.push("--check");
    }
    Ok(bazel(head, "run", &args))
}

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    match *selection {
        Selection::Full => {
            request.online()?;
            Ok(BackendPlan::Run {
                argv: resolver_argv(workspace, set, head, false)?,
                env: Vec::new(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the cabal lock step resolves the whole cabal project again; select the set without a package",
        }),
    }
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    match *selection {
        Selection::Full => {
            request.online()?;
            Ok(CheckPlan::Run {
                argv: resolver_argv(workspace, set, head, true)?,
                env: Vec::new(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the cabal lock step checks the whole cabal project; select the set without a package",
        }),
    }
}
