use super::resolver::resolver;
use super::{
    BackendError, BackendPlan, CheckPlan, Request, Run, Selection, bazel, set_dir, strings,
    swift_argv, swift_identity,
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
    let mut command = vec!["package".to_owned(), "update".to_owned()];
    if let Selection::Packages(ref packages) = *selection {
        command.extend(packages.iter().map(|name| swift_identity(name)));
    }
    let dir = set_dir(workspace, set)?;
    Ok(BackendPlan::Sequence(vec![
        Run {
            argv: swift_argv(workspace, set, head, true, &command)?,
            env: Vec::new(),
        },
        Run {
            argv: bazel(
                head,
                "run",
                &[&resolver(workspace, set)?, "--", "--dir", &dir],
            ),
            env: Vec::new(),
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
                        &[&resolver(workspace, set)?, "--", "--dir", &dir, "--check"],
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
