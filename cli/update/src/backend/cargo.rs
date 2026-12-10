use super::{
    BackendError, BackendPlan, CARGO_CHECK_SELECTIVE, CheckPlan, Ecosystem, Path, ResolvedSet,
    Selection, UvClosure, cargo_repository, cargo_run_argv, configured_fetch_argv, dependency_sets,
    set_dir,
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
    let mut command = vec!["update"];
    if let Selection::Packages(ref packages) = *request {
        for package in packages {
            command.extend(["-p", package.as_str()]);
        }
    }
    let repo = dx_module_bazel::rules_dx_repo(workspace);
    Ok(BackendPlan::Run {
        argv: cargo_run_argv(head, &repo, &manifest, &command),
        env: Vec::new(),
    })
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
