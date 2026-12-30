use super::{
    BackendError, BackendPlan, CheckPlan, Ecosystem, Path, Request, ResolvedSet, Selection, bazel,
    workspace_label,
};

pub(super) fn resolver(workspace: &Path, set: &ResolvedSet) -> Result<String, BackendError> {
    let label = dx_families::hub(set.ecosystem.name())
        .and_then(|hub| hub.resolver.as_deref())
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the setup.hubs entry of this ecosystem names no resolver",
        })?;
    workspace_label(workspace, label)
}

pub(super) fn resolver_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    tail: &[&str],
) -> Result<Vec<String>, BackendError> {
    let resolver = resolver(workspace, set)?;
    let dir = workspace.join(&set.dir);
    let dir_text = dir.to_string_lossy();
    let mut args = vec![resolver.as_str(), "--", "--dir", &dir_text];
    args.extend_from_slice(tail);
    Ok(bazel(head, "run", &args))
}

fn upgrade_flags<'input>(
    set: &ResolvedSet,
    request: &'input Selection,
) -> Result<Vec<&'input str>, BackendError> {
    match *request {
        Selection::Full => match set.ecosystem {
            Ecosystem::Maven => Ok(Vec::new()),
            Ecosystem::Ansible
            | Ecosystem::Apt
            | Ecosystem::Bazel
            | Ecosystem::Bicep
            | Ecosystem::Terraform
            | Ecosystem::Cabal
            | Ecosystem::Cargo
            | Ecosystem::Composer
            | Ecosystem::Cpan
            | Ecosystem::Deno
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
            | Ecosystem::Pub
            | Ecosystem::Ruby
            | Ecosystem::SwiftPm
            | Ecosystem::Uv
            | Ecosystem::Zig => Ok(vec!["--upgrade-all"]),
        },
        Selection::Packages(ref names) => match set.ecosystem {
            Ecosystem::Cabal
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::Julia
            | Ecosystem::Opam
            | Ecosystem::Pub => Ok(names
                .iter()
                .flat_map(|name| ["--upgrade", name.as_str()])
                .collect()),
            Ecosystem::Maven => Err(BackendError::Unsupported {
                set: set.name.clone(),
                reason: "the maven lock step resolves the versions the version catalog names; name a version with `dx update <set>:<package> <version>` or update the whole set",
            }),
            Ecosystem::Ansible
            | Ecosystem::Apt
            | Ecosystem::Bicep
            | Ecosystem::Deno
            | Ecosystem::Terraform
            | Ecosystem::LuaRocks
            | Ecosystem::Zig => Err(BackendError::Unsupported {
                set: set.name.clone(),
                reason: "the lock step resolves the whole set; edit the version in its manifest and update the whole set",
            }),
            Ecosystem::Bazel
            | Ecosystem::Cargo
            | Ecosystem::Composer
            | Ecosystem::Cpan
            | Ecosystem::Go
            | Ecosystem::Hex
            | Ecosystem::Npm
            | Ecosystem::Nuget
            | Ecosystem::PowerShell
            | Ecosystem::Ruby
            | Ecosystem::SwiftPm
            | Ecosystem::Uv => Err(BackendError::Unsupported {
                set: set.name.clone(),
                reason: "the lock step resolves the whole set; name a version with `dx update <set>:<package> <version>` or update the whole set",
            }),
        },
    }
}

pub(super) fn plan(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let Request {
        workspace,
        set,
        selection,
        head,
        ..
    } = *request;
    request.online()?;
    let flags = upgrade_flags(set, selection)?;
    Ok(BackendPlan::Run {
        argv: resolver_argv(workspace, set, head, &flags)?,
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
    if matches!(selection, Selection::Packages(_)) {
        return Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the lock step checks the whole set; select the set without a package",
        });
    }
    request.online()?;
    Ok(CheckPlan::Run {
        argv: resolver_argv(workspace, set, head, &["--check"])?,
        env: Vec::new(),
    })
}
