use super::{
    BackendError, BackendPlan, CheckPlan, Request, ResolvedSet, Selection, UV_HOST_ENV,
    UV_HOST_ENV_REASON, configured_uv_argv,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let upgrades = match *request.selection {
        Selection::Full => vec!["--upgrade".to_owned()],
        Selection::Packages(ref packages) => packages
            .iter()
            .map(|package| format!("--upgrade-package={package}"))
            .collect(),
    };
    lock(request, upgrades)
}

pub(super) fn plan_edit(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    lock(request, Vec::new())
}

fn lock(request: &Request<'_>, upgrades: Vec<String>) -> Result<BackendPlan, BackendError> {
    request.online()?;
    let mut argv = configured_uv_argv(request, false, false)?;
    argv.extend(upgrades);
    Ok(BackendPlan::Run {
        argv,
        env: Vec::new(),
    })
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request {
        set,
        selection,
        offline,
        ..
    } = *request;
    match *selection {
        Selection::Full => Ok(CheckPlan::Run {
            argv: configured_uv_argv(request, true, offline)?,
            env: vec![],
        }),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "uv checks the whole lock; select the set without a package",
        }),
    }
}

pub(super) fn host_env_refusal(
    set: &ResolvedSet,
    lookup: &dyn Fn(&str) -> bool,
) -> Option<BackendError> {
    UV_HOST_ENV
        .iter()
        .any(|key| lookup(key))
        .then(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: UV_HOST_ENV_REASON,
        })
}
