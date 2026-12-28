use super::{
    BackendError, BackendPlan, CheckPlan, Request, Selection, configured_pnpm_argv, npm_env,
    strings,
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
    let command = match *selection {
        Selection::Full => strings(&["install", "--lockfile-only"]),
        Selection::Packages(ref packages) => {
            let update: &[&str] = if set.manifests.len() > 1 {
                &["--recursive", "update"]
            } else {
                &["update"]
            };
            [
                strings(update),
                packages.clone(),
                strings(&["--lockfile-only", "--no-save"]),
            ]
            .concat()
        }
    };
    Ok(BackendPlan::Run {
        argv: configured_pnpm_argv(workspace, head, set, false, &command)?,
        env: npm_env(),
    })
}

pub(super) fn check(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        offline,
        head,
        ..
    } = *request;
    match *selection {
        Selection::Full => {
            let mut command = strings(&["install", "--lockfile-only", "--frozen-lockfile"]);
            if offline {
                command.push("--offline".to_owned());
            }
            Ok(CheckPlan::Run {
                argv: configured_pnpm_argv(workspace, head, set, offline, &command)?,
                env: npm_env(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "pnpm checks the whole lock; select the set without a package",
        }),
    }
}
