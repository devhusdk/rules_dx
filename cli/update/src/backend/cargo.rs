use super::{
    BackendError, BackendPlan, CARGO_CHECK_SELECTIVE, CheckPlan, Ecosystem, Request, Selection,
    cargo_repository, cargo_tools, configured_fetch_argv, dependency_sets, set_dir, tool_cache,
};

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        closure,
        ..
    } = *request;
    request.online()?;
    request.unfrozen()?;
    let manifest = format!(
        "{}/{}",
        set_dir(workspace, set)?,
        Ecosystem::Cargo.manifest_name()
    );
    let (cargo, rustc) = cargo_tools(&set.name, closure)?;
    let home = tool_cache(set, "cargo", "home")?;
    let mut argv = vec![cargo, "update".to_owned()];
    if let Selection::Packages(ref packages) = *selection {
        for package in packages {
            argv.extend(["-p".to_owned(), package.clone()]);
        }
    }
    argv.extend(["--manifest-path".to_owned(), manifest]);
    Ok(BackendPlan::Run {
        argv,
        env: vec![
            ("CARGO_HOME".to_owned(), home),
            ("RUSTC".to_owned(), rustc),
            (
                "CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS".to_owned(),
                "fallback".to_owned(),
            ),
        ],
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
            let repository = cargo_repository(set)?;
            let visible = dependency_sets::cargo_fetch_repository(workspace, set)
                .unwrap_or_else(|| repository.to_owned());
            Ok(CheckPlan::Run {
                argv: configured_fetch_argv(head, &visible, offline),
                env: Vec::new(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: CARGO_CHECK_SELECTIVE,
        }),
    }
}
