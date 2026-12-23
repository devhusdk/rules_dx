use super::{
    BackendError, BackendPlan, CARGO_CHECK_SELECTIVE, CheckPlan, Ecosystem, Path, ResolvedSet,
    Selection, UvClosure, cargo_repository, cargo_tools, configured_fetch_argv, dependency_sets,
    set_dir, tool_cache,
};

pub(super) fn plan(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    _head: &dx_process::BazelHead,
    closure: &UvClosure,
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
    let manifest = format!(
        "{}/{}",
        set_dir(workspace, set)?,
        Ecosystem::Cargo.manifest_name()
    );
    let mut selected = Vec::new();
    if let Selection::Packages(ref packages) = *request {
        for package in packages {
            selected.extend(["-p".to_owned(), package.clone()]);
        }
    }
    let (argv, env) = update(&set.name, manifest, selected, closure)?;
    Ok(BackendPlan::Run { argv, env })
}

pub type CargoRun = (Vec<String>, Vec<(String, String)>);

#[inline]
pub fn cargo_workspace_update(
    manifest: String,
    closure: &UvClosure,
) -> Result<CargoRun, BackendError> {
    update(
        Ecosystem::Cargo.lockfile(),
        manifest,
        vec!["--workspace".to_owned()],
        closure,
    )
}

fn update(
    name: &str,
    manifest: String,
    selected: Vec<String>,
    closure: &UvClosure,
) -> Result<CargoRun, BackendError> {
    let (cargo, rustc) = cargo_tools(name, closure)?;
    let home = tool_cache(name, "cargo", "home")?;
    let mut argv = vec![cargo, "update".to_owned()];
    argv.extend(selected);
    argv.extend(["--manifest-path".to_owned(), manifest]);
    Ok((
        argv,
        vec![
            ("CARGO_HOME".to_owned(), home),
            ("RUSTC".to_owned(), rustc),
            (
                "CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS".to_owned(),
                "fallback".to_owned(),
            ),
        ],
    ))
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
