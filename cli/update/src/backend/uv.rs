use super::{
    BackendError, BackendPlan, CheckPlan, Request, ResolvedSet, Selection, UV_HOST_ENV,
    UV_HOST_ENV_REASON, configured_uv_argv,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        set,
        selection,
        closure,
        ..
    } = *request;
    match *selection {
        Selection::Full => {
            request.online()?;
            request.unfrozen()?;
            Ok(BackendPlan::Run {
                argv: configured_uv_argv(set, closure, false, false)?,
                env: vec![],
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "uv repin refreshes the whole uv lock; select the set without a package",
        }),
    }
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request {
        set,
        selection,
        offline,
        closure,
        ..
    } = *request;
    match *selection {
        Selection::Full => Ok(CheckPlan::Run {
            argv: configured_uv_argv(set, closure, true, offline)?,
            env: vec![],
        }),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "uv repin refreshes the whole uv lock; select the set without a package",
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
