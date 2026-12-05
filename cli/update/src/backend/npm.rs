use super::{
    BackendError, BackendPlan, CheckPlan, Path, ResolvedSet, Selection, UvClosure,
    configured_node_argv, configured_pnpm_argv, dependency_sets, npm_env, strings,
};
use dx_adopt::dependency_sets::NpmBackend;

pub(super) fn plan(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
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
    let backend = dependency_sets::npm_backend(set)?;
    let command = match *request {
        Selection::Full => match backend {
            Some(NpmBackend::Yarn) => strings(&["install", "--mode=update-lockfile"]),
            Some(NpmBackend::Npm) => {
                strings(&["install", "--package-lock-only", "--ignore-scripts"])
            }
            _ => strings(&["install", "--lockfile-only"]),
        },
        Selection::Packages(ref packages) => {
            let (lead, trail) = match backend {
                Some(NpmBackend::Yarn) => (&["up"][..], &["--mode=update-lockfile"][..]),
                Some(NpmBackend::Npm) => (
                    &["update"][..],
                    &["--package-lock-only", "--ignore-scripts"][..],
                ),
                _ => (&["update"][..], &["--lockfile-only"][..]),
            };
            [strings(lead), packages.clone(), strings(trail)].concat()
        }
    };
    let argv = match configured_node_argv(workspace, set, closure, &command)? {
        Some(argv) => argv,
        None => configured_pnpm_argv(workspace, head, set, false, &command)?,
    };
    Ok(BackendPlan::Run {
        argv,
        env: npm_env(),
    })
}

pub(super) fn check(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    head: &dx_process::BazelHead,
    closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    match *request {
        Selection::Full => {
            let backend = dependency_sets::npm_backend(set)?;
            let mut command = match backend {
                Some(NpmBackend::Yarn) => {
                    strings(&["install", "--immutable", "--mode=update-lockfile"])
                }
                Some(NpmBackend::Npm) => strings(&["ci", "--dry-run", "--ignore-scripts"]),
                _ => strings(&["install", "--lockfile-only", "--frozen-lockfile"]),
            };
            if offline && backend != Some(NpmBackend::Yarn) {
                command.push("--offline".to_owned());
            }
            let argv = match configured_node_argv(workspace, set, closure, &command)? {
                Some(argv) => argv,
                None => configured_pnpm_argv(workspace, head, set, offline, &command)?,
            };
            Ok(CheckPlan::Run {
                argv,
                env: npm_env(),
            })
        }
        Selection::Packages(_) => Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the npm package manager checks the whole lock; select the set without a package",
        }),
    }
}
