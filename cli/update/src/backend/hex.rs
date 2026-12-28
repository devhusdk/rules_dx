use super::resolver::resolver;
use super::{
    BackendError, BackendPlan, CheckPlan, Path, Request, ResolvedSet, Run, Selection, StagedRun,
    hex_staged, hex_whole_lock, resolver_run_argv,
};

fn with_refresh(
    staged: StagedRun,
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    tail: &[&str],
) -> Result<StagedRun, BackendError> {
    let dir = workspace.join(&set.dir);
    let mut argv = resolver_run_argv(
        head,
        &resolver(workspace, set)?,
        &["--dir", &dir.to_string_lossy()],
    );
    argv.extend(tail.iter().map(|arg| (*arg).to_owned()));
    Ok(StagedRun {
        added: None,
        refresh: vec![Run {
            argv,
            env: Vec::new(),
        }],
        ..staged
    })
}

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    let packages = match *selection {
        Selection::Full => vec!["--all".to_owned()],
        Selection::Packages(ref packages) => packages.clone(),
    };
    Ok(BackendPlan::Staged(with_refresh(
        hex_staged(request, "deps.update", &packages)?,
        workspace,
        set,
        head,
        &[],
    )?))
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
        Selection::Full => Ok(CheckPlan::Staged(with_refresh(
            hex_staged(request, "deps.get", &[])?,
            workspace,
            set,
            head,
            &["--check"],
        )?)),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: hex_whole_lock()?,
        }),
    }
}
