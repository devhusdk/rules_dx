use crate::audit_error::AuditError;
use crate::audit_locks::parse_one_lock;
use crate::audit_security::resolve_mirrors;
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets::{self, Ecosystem, ResolvedSet};
use dx_audit::vuln::PackageSource;
use dx_exec_core::audit_policy;
use dx_update::discover::{Origin, Origins};
use std::path::Path;

#[inline]
pub fn package_origins(workspace: &Path, set: &ResolvedSet) -> Result<Origins, AuditError> {
    if !records_registries(set.ecosystem) {
        return Ok(Origins::Public);
    }
    let policy = audit_policy::load_security_policy(workspace)?;
    let files: Vec<&String> = match set.ecosystem {
        Ecosystem::Hex => dependency_sets::json_locks(set).collect(),
        _ => set.locks.iter().collect(),
    };
    let mut packages = Vec::new();
    for rel in files {
        if let Some(text) = audit_policy::read_policy_text(workspace, rel)? {
            packages.append(&mut parse_one_lock(workspace, set.ecosystem, rel, &text)?);
        }
    }
    let _mirrored = resolve_mirrors(&policy, &mut packages);
    let mut sources: BTreeMap<String, Vec<PackageSource>> = BTreeMap::new();
    for package in packages {
        sources
            .entry(package.name)
            .or_default()
            .push(package.source);
    }
    Ok(Origins::locked(sources.into_iter().map(|(name, found)| {
        let origin = origin(set.ecosystem, &found);
        (name, origin)
    })))
}

fn origin(ecosystem: Ecosystem, sources: &[PackageSource]) -> Origin {
    let mut others = sources
        .iter()
        .filter(|&source| *source != PackageSource::Registry);
    let has_public = sources.contains(&PackageSource::Registry);
    match others.next() {
        Some(other) if !has_public || is_any_remote(ecosystem) => {
            Origin::Withheld(format!("dx does not look up packages from {other}"))
        }
        _ => Origin::Public,
    }
}

fn is_any_remote(ecosystem: Ecosystem) -> bool {
    ecosystem == Ecosystem::Ruby
}

const fn records_registries(ecosystem: Ecosystem) -> bool {
    match ecosystem {
        Ecosystem::Cargo
        | Ecosystem::Composer
        | Ecosystem::Hex
        | Ecosystem::Julia
        | Ecosystem::Maven
        | Ecosystem::Npm
        | Ecosystem::Nuget
        | Ecosystem::Pub
        | Ecosystem::Ruby
        | Ecosystem::Uv => true,
        Ecosystem::Ansible
        | Ecosystem::Bazel
        | Ecosystem::Bicep
        | Ecosystem::Cabal
        | Ecosystem::Cpan
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Go
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::PowerShell
        | Ecosystem::SwiftPm
        | Ecosystem::Zig => false,
    }
}
