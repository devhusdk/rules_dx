use super::{BackendError, BackendPlan, CheckPlan, Ecosystem, Path, ResolvedSet, Selection, bazel};

pub(super) fn resolver(set: &ResolvedSet) -> Result<&'static str, BackendError> {
    dx_families::hub(set.ecosystem.name())
        .and_then(|hub| hub.resolver.as_deref())
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the setup.hubs entry of this ecosystem names no resolver",
        })
}

fn resolver_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    tail: &[&str],
) -> Result<Vec<String>, BackendError> {
    let resolver = resolver(set)?;
    let dir = workspace.join(&set.dir);
    let dir_text = dir.to_string_lossy();
    let mut args = vec![resolver, "--", "--dir", &dir_text];
    args.extend_from_slice(tail);
    Ok(bazel(head, "run", &args))
}

fn upgrade_flags<'input>(
    set: &ResolvedSet,
    request: &'input Selection,
) -> Result<Vec<&'input str>, BackendError> {
    match *request {
        Selection::Full => match set.ecosystem {
            Ecosystem::Pub => Ok(vec!["--upgrade-all"]),
            Ecosystem::Ansible
            | Ecosystem::Bazel
            | Ecosystem::Bicep
            | Ecosystem::Cabal
            | Ecosystem::Cargo
            | Ecosystem::Composer
            | Ecosystem::Cpan
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::Go
            | Ecosystem::Hex
            | Ecosystem::Julia
            | Ecosystem::LuaRocks
            | Ecosystem::Maven
            | Ecosystem::Npm
            | Ecosystem::Nuget
            | Ecosystem::Opam
            | Ecosystem::PowerShell
            | Ecosystem::Ruby
            | Ecosystem::SwiftPm
            | Ecosystem::Uv
            | Ecosystem::Zig => Ok(Vec::new()),
        },
        Selection::Packages(ref names) => match set.ecosystem {
            Ecosystem::Pub => Ok(names
                .iter()
                .flat_map(|name| ["--upgrade", name.as_str()])
                .collect()),
            Ecosystem::Maven => Err(BackendError::Unsupported {
                set: set.name.clone(),
                reason: "the maven lock step resolves the versions the version catalog names; edit the catalog or update the whole set",
            }),
            Ecosystem::Ansible
            | Ecosystem::Bazel
            | Ecosystem::Bicep
            | Ecosystem::Cabal
            | Ecosystem::Cargo
            | Ecosystem::Composer
            | Ecosystem::Cpan
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::Go
            | Ecosystem::Hex
            | Ecosystem::Julia
            | Ecosystem::LuaRocks
            | Ecosystem::Npm
            | Ecosystem::Nuget
            | Ecosystem::Opam
            | Ecosystem::PowerShell
            | Ecosystem::Ruby
            | Ecosystem::SwiftPm
            | Ecosystem::Uv
            | Ecosystem::Zig => Err(BackendError::Unsupported {
                set: set.name.clone(),
                reason: "the lock step resolves the whole set; update the whole set",
            }),
        },
    }
}

pub(super) fn plan(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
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
    let flags = upgrade_flags(set, request)?;
    Ok(BackendPlan::Run {
        argv: resolver_argv(workspace, set, head, &flags)?,
        env: Vec::new(),
    })
}

pub(super) fn check(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    head: &dx_process::BazelHead,
) -> Result<CheckPlan, BackendError> {
    if matches!(request, Selection::Packages(_)) {
        return Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the lock step checks the whole set; select the set without a package",
        });
    }
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    Ok(CheckPlan::Run {
        argv: resolver_argv(workspace, set, head, &["--check"])?,
        env: Vec::new(),
    })
}
