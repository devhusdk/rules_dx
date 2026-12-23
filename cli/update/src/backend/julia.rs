use super::{
    BackendError, BackendPlan, CheckPlan, Request, Run, Selection, bazel, dependency_sets,
    julia_env, lang_command, set_dir,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    request.online()?;
    request.unfrozen()?;
    let Some(resolve) = dependency_sets::julia_target_label(workspace, set, "julia_pkg_resolve")?
    else {
        return Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "add a julia_pkg_resolve from @rules_dx//julia:defs.bzl next to the lock JSON; it keeps the lock JSON in step with the Pkg manifest",
        });
    };
    let dir = set_dir(workspace, set)?;
    let mut update = vec![
        lang_command(set, "julia", "pkg_update")?,
        "--",
        dir.as_str(),
    ];
    if let Selection::Packages(ref packages) = *selection {
        update.extend(packages.iter().map(String::as_str));
    }
    Ok(BackendPlan::Sequence(vec![
        Run {
            argv: bazel(head, "run", &update),
            env: julia_env(set)?,
        },
        Run {
            argv: bazel(head, "run", &[resolve.as_str()]),
            env: julia_env(set)?,
        },
    ]))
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
            let Some(test) =
                dependency_sets::julia_target_label(workspace, set, "julia_pkg_resolve_test")?
            else {
                return Err(BackendError::Unsupported {
                    set: set.name.clone(),
                    reason: "add a julia_pkg_resolve_test from @rules_dx//julia:defs.bzl next to the lock JSON; dx checks the set by running it",
                });
            };
            Ok(CheckPlan::Run {
                argv: bazel(head, "test", &[test.as_str()]),
                env: Vec::new(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "julia_pkg_resolve_test checks the whole Pkg manifest; select the set without a package",
        }),
    }
}
