use super::resolver::{self, resolver, resolver_argv};
use super::{
    BackendError, BackendPlan, CheckPlan, DxError, Path, Request, ResolvedSet, Run, Selection,
    bazel, carton_argv, carton_env, set_dir, shell,
};

const PERL_PINS: &str = include_str!("../../../../perl/pins.json");

const EMPTY_INSTALL_DIR: &str = " rm -rf \"$PERL_CARTON_PATH\" &&";

pub(crate) const REUSE_OR_EMPTY_INSTALL_DIR: &str = r#" if [ -f "$PERL_CARTON_PATH/dx.cpanfile" ] && cmp -s cpanfile.snapshot "$PERL_CARTON_PATH/dx.snapshot" && ! grep -Fqxv -f cpanfile "$PERL_CARTON_PATH/dx.cpanfile"; then rm "$PERL_CARTON_PATH/dx.cpanfile"; else rm -rf "$PERL_CARTON_PATH"; fi &&"#;

pub(crate) const RECORD_INSTALLED: &str = r#" cp cpanfile.snapshot "$PERL_CARTON_PATH/dx.snapshot" && cp cpanfile "$PERL_CARTON_PATH/dx.pending" &&"#;

pub(crate) const CONFIRM_INSTALLED: &str =
    r#" mv "$PERL_CARTON_PATH/dx.pending" "$PERL_CARTON_PATH/dx.cpanfile" &&"#;

const FORGET_INSTALLED: &str = " rm -f \"$PERL_CARTON_PATH/dx.cpanfile\" &&";

pub(super) fn install_dir_name(set: &ResolvedSet) -> Result<String, BackendError> {
    serde_json::from_str::<serde_json::Value>(PERL_PINS)
        .ok()
        .and_then(|pins| {
            let version = pins.pointer("/archives/rules_perl/version")?.as_str()?;
            Some(format!("local-{version}"))
        })
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: "perl/pins.json names no rules_perl version",
        })
}

pub(super) fn plan_edit(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    match *request.selection {
        Selection::Full => install_then_lock(request),
        Selection::Packages(_) => plan(request),
    }
}

fn install_then_lock(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        head,
        ..
    } = *request;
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

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    match *selection {
        Selection::Full if !has_snapshot(workspace, set)? => install_then_lock(request),
        Selection::Full => resolver::plan(request),
        Selection::Packages(ref modules) => {
            request.online()?;
            let dir = workspace.join(&set.dir);
            let mut command = vec!["update"];
            command.extend(modules.iter().map(String::as_str));
            Ok(BackendPlan::Sequence(vec![
                Run {
                    argv: carton_argv(
                        workspace,
                        set,
                        head,
                        REUSE_OR_EMPTY_INSTALL_DIR,
                        &["install"],
                    )?,
                    env: carton_env(set)?,
                },
                Run {
                    argv: carton_argv(workspace, set, head, RECORD_INSTALLED, &command)?,
                    env: carton_env(set)?,
                },
                Run {
                    argv: bazel(
                        head,
                        "run",
                        &[
                            &format!(
                                "--run_under=cd {} &&{CONFIRM_INSTALLED}",
                                shell::quote(&set_dir(workspace, set)?)
                            ),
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
                argv: carton_argv(
                    workspace,
                    set,
                    head,
                    FORGET_INSTALLED,
                    &["install", "--deployment"],
                )?,
                env: carton_env(set)?,
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "carton checks the whole snapshot; select the set without a package",
        }),
    }
}
