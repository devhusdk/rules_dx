use super::resolver::resolver;
use super::{
    BackendError, BackendPlan, CheckPlan, Request, Selection, bazel, composer_argv, composer_env,
    lang_command,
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
    let dir = workspace.join(&set.dir);
    let dir_text = dir.to_string_lossy();
    let resolver = resolver(workspace, set)?;
    let mut args = vec![resolver.as_str(), "--", "--dir", &dir_text];
    match *selection {
        Selection::Full => args.push("--upgrade-all"),
        Selection::Packages(ref packages) => {
            for package in packages {
                args.extend(["--upgrade", package]);
            }
        }
    }
    Ok(BackendPlan::Run {
        argv: bazel(head, "run", &args),
        env: Vec::new(),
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
        Selection::Full => Ok(CheckPlan::Run {
            argv: composer_argv(
                workspace,
                set,
                head,
                &lang_command(workspace, set, "php", "composer")?,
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
