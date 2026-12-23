use super::{
    BackendError, BackendPlan, CheckPlan, Path, ResolvedSet, Run, Selection, UvClosure, bazel,
    dependency_sets, julia_env, lang_command, set_dir,
};

pub(super) fn plan(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
    _closure: &UvClosure,
) -> Result<BackendPlan, BackendError> {
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    if frozen {
        return Err(BackendError::FrozenLocked {
            set: set.name.clone(),
        });
    }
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
    if let Selection::Packages(ref packages) = *request {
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

pub(super) fn check(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    head: &dx_process::BazelHead,
    _closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    match *request {
        Selection::Full => {
            if offline {
                return Err(BackendError::OfflineRequired {
                    set: set.name.clone(),
                });
            }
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
