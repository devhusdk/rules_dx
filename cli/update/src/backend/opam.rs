use super::resolver::{self, resolver};
use super::{
    BackendError, BackendPlan, CheckPlan, Request, Run, Selection, bazel, opam_argv, opam_env,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    match *selection {
        Selection::Full => resolver::plan(request),
        Selection::Packages(ref packages) => {
            request.online()?;
            request.unfrozen()?;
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
