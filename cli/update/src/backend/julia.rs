use super::{
    BackendError, BackendPlan, CheckPlan, Request, Run, Selection, bazel, julia_env, lang_command,
    set_dir,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        closure,
        ..
    } = *request;
    request.online()?;
    let Some(resolve) = closure.julia.readable()?.resolve.as_deref() else {
        return Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "add a julia_pkg_resolve from @rules_dx//julia:defs.bzl next to the lock JSON; it keeps the lock JSON in step with the Pkg manifest",
        });
    };
    let dir = set_dir(workspace, set)?;
    let pkg_update = lang_command(workspace, set, "julia", "pkg_update")?;
    let mut update = vec![pkg_update.as_str(), "--", dir.as_str()];
    if let Selection::Packages(ref packages) = *selection {
        update.extend(packages.iter().map(String::as_str));
    }
    Ok(BackendPlan::Sequence(vec![
        Run {
            argv: bazel(head, "run", &update),
            env: julia_env(set)?,
        },
        Run {
            argv: bazel(head, "run", &[resolve]),
            env: julia_env(set)?,
        },
    ]))
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request {
        set,
        selection,
        head,
        closure,
        ..
    } = *request;
    match *selection {
        Selection::Full => {
            request.online()?;
            let Some(test) = closure.julia.readable()?.resolve_test.as_deref() else {
                return Err(BackendError::Unsupported {
                    set: set.name.clone(),
                    reason: "add a julia_pkg_resolve_test from @rules_dx//julia:defs.bzl next to the lock JSON; dx checks the set by running it",
                });
            };
            Ok(CheckPlan::Run {
                argv: bazel(head, "test", &[test]),
                env: Vec::new(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "julia_pkg_resolve_test checks the whole Pkg manifest; select the set without a package",
        }),
    }
}
