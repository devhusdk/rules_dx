use super::resolver::{self, resolver, resolver_argv};
use super::{
    BackendError, BackendPlan, CheckPlan, DxError, Path, Request, ResolvedSet, Run, Selection,
    bazel, carton_argv, carton_env,
};

const EMPTY_INSTALL_DIR: &str = " rm -rf \"$PERL_CARTON_PATH\" &&";

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    match *selection {
        Selection::Full if !has_snapshot(workspace, set)? => {
            request.online()?;
            Ok(BackendPlan::Sequence(vec![
                Run {
                    argv: carton_argv(workspace, set, head, EMPTY_INSTALL_DIR, &["install"])?,
                    env: carton_env(set)?,
                },
                Run {
                    argv: resolver_argv(workspace, set, head, &[])?,
                    env: Vec::new(),
                },
            ]))
        }
        Selection::Full => resolver::plan(request),
        Selection::Packages(ref modules) => {
            request.online()?;
            let dir = workspace.join(&set.dir);
            let mut command = vec!["update"];
            command.extend(modules.iter().map(String::as_str));
            Ok(BackendPlan::Sequence(vec![
                Run {
                    argv: carton_argv(workspace, set, head, EMPTY_INSTALL_DIR, &["install"])?,
                    env: carton_env(set)?,
                },
                Run {
                    argv: carton_argv(workspace, set, head, "", &command)?,
                    env: carton_env(set)?,
                },
                Run {
                    argv: bazel(
                        head,
                        "run",
                        &[
                            &resolver(workspace, set)?,
                            "--",
                            "--dir",
                            &dir.to_string_lossy(),
                        ],
                    ),
                    env: carton_env(set)?,
                },
            ]))
        }
    }
}

fn has_snapshot(workspace: &Path, set: &ResolvedSet) -> Result<bool, BackendError> {
    let state = dx_families::hub("cpan")
        .and_then(|hub| hub.state.as_deref())
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the setup.hubs entry of this ecosystem names no state file",
        })?;
    let path = workspace.join(&set.dir).join(state);
    path.try_exists().map_err(|error| BackendError::Read {
        detail: DxError::from_io(format!("cannot read {}", path.display()), &error),
    })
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
                argv: carton_argv(workspace, set, head, "", &["install", "--deployment"])?,
                env: carton_env(set)?,
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "carton checks the whole snapshot; select the set without a package",
        }),
    }
}
