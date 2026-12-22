use super::resolver::{self, resolver};
use super::{
    BackendError, BackendPlan, CheckPlan, Path, ResolvedSet, Run, Selection, UvClosure, bazel,
    opam_argv, opam_env,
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
    match *request {
        Selection::Full => resolver::plan(workspace, set, request, offline, frozen, head),
        Selection::Packages(ref packages) => {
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
            let Some(manifest) = set
                .manifests
                .first()
                .and_then(|map_value| map_value.rsplit('/').next())
            else {
                return Err(BackendError::Unsupported {
                    set: set.name.clone(),
                    reason: "the set has no .opam file",
                });
            };
            let mut upgrade = vec!["upgrade"];
            upgrade.extend(packages.iter().map(String::as_str));
            Ok(BackendPlan::Sequence(vec![
                Run {
                    argv: opam_argv(workspace, set, head, &upgrade)?,
                    env: opam_env(set)?,
                },
                Run {
                    argv: opam_argv(workspace, set, head, &["lock", manifest])?,
                    env: opam_env(set)?,
                },
                Run {
                    argv: bazel(
                        head,
                        "run",
                        &[
                            resolver(set)?,
                            "--",
                            "--dir",
                            &workspace.join(&set.dir).to_string_lossy(),
                        ],
                    ),
                    env: Vec::new(),
                },
            ]))
        }
    }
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
            Ok(CheckPlan::Run {
                argv: opam_argv(
                    workspace,
                    set,
                    head,
                    &[
                        "install",
                        "--locked",
                        "--deps-only",
                        "--dry-run",
                        "--show-actions",
                        ".",
                    ],
                )?,
                env: opam_env(set)?,
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "opam checks the whole .opam.locked file; select the set without a package",
        }),
    }
}
