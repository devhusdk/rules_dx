use super::resolver::resolver;
use super::{
    BackendError, BackendPlan, CheckPlan, Path, ResolvedSet, Run, Selection, StagedRun, UvClosure,
    hex_staged, hex_whole_lock, is_rebar, rebar_staged, resolver_run_argv,
};

fn with_refresh(
    staged: StagedRun,
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    tail: &[&str],
) -> Result<StagedRun, BackendError> {
    let dir = workspace.join(&set.dir);
    let mut argv = resolver_run_argv(head, resolver(set)?, &dir.to_string_lossy());
    argv.extend(tail.iter().map(|arg| (*arg).to_owned()));
    Ok(StagedRun {
        refresh: vec![Run {
            argv,
            env: Vec::new(),
        }],
        ..staged
    })
}

pub(super) fn plan(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
    _closure: &UvClosure,
) -> Result<BackendPlan, BackendError> {
    let rebar = is_rebar(set)?;
    if frozen {
        return Err(BackendError::FrozenLocked {
            set: set.name.clone(),
        });
    }
    if rebar {
        let args = match *request {
            Selection::Full => vec!["upgrade".to_owned(), "--all".to_owned()],
            Selection::Packages(ref packages) => {
                vec!["upgrade".to_owned(), packages.join(",")]
            }
        };
        Ok(BackendPlan::Staged(with_refresh(
            rebar_staged(set, head, offline, &args)?,
            workspace,
            set,
            head,
            &[],
        )?))
    } else {
        let packages = match *request {
            Selection::Full => vec!["--all".to_owned()],
            Selection::Packages(ref packages) => packages.clone(),
        };
        Ok(BackendPlan::Staged(with_refresh(
            hex_staged(set, head, offline, "deps.update", &packages)?,
            workspace,
            set,
            head,
            &[],
        )?))
    }
}

pub(super) fn check(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    head: &dx_process::BazelHead,
    _closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    let rebar = is_rebar(set)?;
    match *request {
        Selection::Full if rebar => Ok(CheckPlan::Staged(with_refresh(
            rebar_staged(set, head, offline, &["lock".to_owned()])?,
            workspace,
            set,
            head,
            &["--check"],
        )?)),
        Selection::Packages(_) if rebar => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "rebar3 lock checks the whole rebar.lock; select the set without a package",
        }),
        Selection::Full => Ok(CheckPlan::Staged(with_refresh(
            hex_staged(set, head, offline, "deps.get", &[])?,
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
