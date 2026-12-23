use super::{BackendError, BackendPlan, CheckPlan, Request, Selection};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request { set, selection, .. } = *request;
    match *selection {
        Selection::Full => Ok(BackendPlan::Noop),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "bazel module pins change with `dx update <set>:<module> <version>`; refresh the lock with `bazel mod deps`",
        }),
    }
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request { set, selection, .. } = *request;
    match *selection {
        Selection::Full => Ok(CheckPlan::Pinned),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "bazel module pins change with `dx update <set>:<module> <version>`; refresh the lock with `bazel mod deps`",
        }),
    }
}
