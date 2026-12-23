use super::{BackendError, BackendPlan, CheckPlan, Request, Selection, pub_argv, pub_env};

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
    let mut command = vec!["upgrade"];
    if let Selection::Packages(ref packages) = *selection {
        command.extend(packages.iter().map(String::as_str));
    }
    Ok(BackendPlan::Run {
        argv: pub_argv(workspace, set, head, &command)?,
        env: pub_env(set)?,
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
            let mut command = vec!["get", "--enforce-lockfile"];
            if offline {
                command.push("--offline");
            }
            Ok(CheckPlan::Run {
                argv: pub_argv(workspace, set, head, &command)?,
                env: pub_env(set)?,
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "dart pub get checks the whole lock file; select the set without a package",
        }),
    }
}
