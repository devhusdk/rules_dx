use super::{BackendError, BackendPlan, CheckPlan, Request, Selection};

const REASON: &str = "an apt lock holds the packages of the snapshot in MODULE.bazel; move the snapshot, then run `bazel run @<set>//:lock`";

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    refuse_packages(request).map(|()| BackendPlan::Noop)
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    refuse_packages(request).map(|()| CheckPlan::Pinned)
}

fn refuse_packages(request: &Request<'_>) -> Result<(), BackendError> {
    let Request { set, selection, .. } = *request;
    match *selection {
        Selection::Full => Ok(()),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: REASON,
        }),
    }
}
