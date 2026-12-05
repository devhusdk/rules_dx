use super::resolver::resolver;
use super::{
    BackendError, BackendPlan, CheckPlan, Path, ResolvedSet, Run, Selection, UvClosure, bazel,
    set_dir, strings, swift_argv, swift_identity,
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
    let mut command = vec!["package".to_owned(), "update".to_owned()];
    if let Selection::Packages(ref packages) = *request {
        command.extend(packages.iter().map(|name| swift_identity(name)));
    }
    let dir = set_dir(workspace, set)?;
    Ok(BackendPlan::Sequence(vec![
        Run {
            argv: swift_argv(workspace, set, head, true, &command)?,
            env: Vec::new(),
        },
        Run {
            argv: bazel(head, "run", &[resolver(set)?, "--", "--dir", &dir]),
            env: Vec::new(),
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
            let dir = set_dir(workspace, set)?;
            Ok(CheckPlan::Sequence(vec![
                Run {
                    argv: swift_argv(
                        workspace,
                        set,
                        head,
                        false,
                        &strings(&["package", "resolve"]),
                    )?,
                    env: Vec::new(),
                },
                Run {
                    argv: bazel(
                        head,
                        "run",
                        &[resolver(set)?, "--", "--dir", &dir, "--check"],
                    ),
                    env: Vec::new(),
                },
            ]))
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "swift package resolve checks the whole resolved file; select the set without a package",
        }),
    }
}
