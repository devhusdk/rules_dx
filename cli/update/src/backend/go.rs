use super::{
    BackendError, BackendPlan, CheckPlan, GO_HOST_ENV, GO_HOST_ENV_REASON, Request, ResolvedSet,
    Selection, go_staged, go_whole_graph,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request { set, selection, .. } = *request;
    match *selection {
        Selection::Full => {
            request.unfrozen()?;
            Ok(BackendPlan::Staged(go_staged(request)?))
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: go_whole_graph()?,
        }),
    }
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request { set, selection, .. } = *request;
    match *selection {
        Selection::Full => Ok(CheckPlan::Staged(go_staged(request)?)),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: go_whole_graph()?,
        }),
    }
}

pub(super) fn host_env_refusal(
    set: &ResolvedSet,
    lookup: &dyn Fn(&str) -> bool,
) -> Option<BackendError> {
    GO_HOST_ENV
        .iter()
        .any(|key| lookup(key))
        .then(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: GO_HOST_ENV_REASON,
        })
}
