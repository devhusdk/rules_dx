use super::resolver::resolver;
use super::{
    BackendError, BackendPlan, CheckPlan, Path, ResolvedSet, Selection, UvClosure, bazel,
    composer_argv, composer_env, lang_command,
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
    let dir = workspace.join(&set.dir);
    let dir_text = dir.to_string_lossy();
    let mut args = vec![resolver(set)?, "--", "--dir", &dir_text];
    if let Selection::Packages(ref packages) = *request {
        for package in packages {
            args.extend(["--upgrade", package]);
        }
    }
    Ok(BackendPlan::Run {
        argv: bazel(head, "run", &args),
        env: Vec::new(),
    })
}

pub(super) fn check(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    _offline: bool,
    head: &dx_process::BazelHead,
    _closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    match *request {
        Selection::Full => Ok(CheckPlan::Run {
            argv: composer_argv(
                workspace,
                set,
                head,
                lang_command(set, "php", "composer")?,
                &["validate", "--check-lock", "--no-check-publish"],
            )?,
            env: composer_env(set)?,
        }),
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "composer validates the whole lock; select the set without a package",
        }),
    }
}
