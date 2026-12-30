use crate::audit_error::AuditError;
use crate::audit_locks::{beside, npm_registries, parse_one_lock};
use crate::audit_security::resolve_mirrors;
use alloc::collections::BTreeMap;
use dx_adopt::dependency_sets::{self, Ecosystem, ResolvedSet};
use dx_audit::locks;
use dx_audit::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_exec_core::audit_policy;
use dx_update::discover::{Origin, Origins};
use std::path::Path;

#[inline]
pub fn package_origins(workspace: &Path, set: &ResolvedSet) -> Result<Origins, AuditError> {
    if !records_registries(set.ecosystem) {
        return Ok(Origins::Public);
    }
    let mut sources: BTreeMap<String, Vec<PackageSource>> = BTreeMap::new();
    for package in locked_packages(workspace, set)? {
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

fn locked_packages(workspace: &Path, set: &ResolvedSet) -> Result<Vec<LockedPackage>, AuditError> {
    let policy = audit_policy::load_security_policy(workspace)?;
    let mut packages = Vec::new();
    for rel in version_files(set) {
        if let Some(text) = audit_policy::read_policy_text(workspace, rel)? {
            packages.append(&mut parse_one_lock(workspace, set.ecosystem, rel, &text)?);
        }
    }
    let _mirrored = resolve_mirrors(&policy, &mut packages);
    Ok(packages)
}

#[must_use]
#[inline]
pub fn version_files(set: &ResolvedSet) -> Vec<&String> {
    match set.ecosystem {
        Ecosystem::Go => set.manifests.iter().collect(),
        Ecosystem::Hex => dependency_sets::json_locks(set).collect(),
        _ => set.locks.iter().collect(),
    }
}

#[inline]
pub fn lock_packages(
    workspace: &Path,
    ecosystem: Ecosystem,
    rel: &str,
    text: &str,
) -> Result<Vec<LockedPackage>, AuditError> {
    parse_one_lock(workspace, ecosystem, rel, text)
}

fn locked_registries(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<Vec<PackageSource>, AuditError> {
    let other = locked_packages(workspace, set)?
        .into_iter()
        .map(|package| package.source)
        .find(|source| {
            matches!(
                *source,
                PackageSource::PrivateRegistry(_) | PackageSource::UnnamedRegistry
            )
        });
    Ok(vec![other.unwrap_or(PackageSource::Registry)])
}

#[inline]
pub fn origin_of_addition(
    workspace: &Path,
    set: &ResolvedSet,
    name: &str,
) -> Result<Origin, AuditError> {
    if let Some(origin) = package_origins(workspace, set)?.listed(name) {
        return Ok(origin.clone());
    }
    let policy = audit_policy::load_security_policy(workspace)?;
    let mut packages: Vec<LockedPackage> = configured_sources(workspace, set, name)?
        .into_iter()
        .map(|source| LockedPackage {
            source,
            ..LockedPackage::new(set.ecosystem.name(), name, "")
        })
        .collect();
    let _mirrored = resolve_mirrors(&policy, &mut packages);
    let sources: Vec<PackageSource> = packages.into_iter().map(|package| package.source).collect();
    Ok(origin(set.ecosystem, &sources))
}

fn configured_sources(
    workspace: &Path,
    set: &ResolvedSet,
    name: &str,
) -> Result<Vec<PackageSource>, AuditError> {
    let invalid = |rel: &str, detail: DxError| AuditError::LockParse {
        rel: rel.to_owned(),
        detail,
    };
    match set.ecosystem {
        Ecosystem::Cargo => {
            let mut configs = Vec::new();
            for folder in Path::new(&set.dir).ancestors() {
                for file in [".cargo/config", ".cargo/config.toml"] {
                    let rel = beside(&folder.to_string_lossy(), file);
                    if let Some(text) = audit_policy::read_policy_text(workspace, &rel)? {
                        configs.push(
                            locks::cargo_config(&text).map_err(|detail| invalid(&rel, detail))?,
                        );
                    }
                }
            }
            Ok(vec![locks::configured_crate_source(&configs)])
        }
        Ecosystem::Npm => Ok(locks::configured_npm_sources(
            name,
            &npm_registries(workspace, &set.dir)?,
        )),
        Ecosystem::Ruby => {
            let config =
                audit_policy::read_policy_text(workspace, &beside(&set.dir, ".bundle/config"))?;
            let mut sources = Vec::new();
            for manifest in &set.manifests {
                let gemfile =
                    audit_policy::read_policy_text(workspace, manifest)?.unwrap_or_default();
                let found = locks::configured_gem_sources(&gemfile, config.as_deref())
                    .map_err(|detail| invalid(manifest, detail))?;
                sources.extend(found);
            }
            Ok(sources)
        }
        Ecosystem::Go => {
            let settings = dependency_sets::go_settings(workspace)?;
            Ok(locks::configured_go_sources(name, &settings))
        }
        Ecosystem::Uv => {
            dependency_sets::check_backend_settings(workspace, set)?;
            Ok(vec![PackageSource::Registry])
        }
        other if records_registries(other) => locked_registries(workspace, set),
        _ => Ok(vec![PackageSource::Registry]),
    }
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
    matches!(
        ecosystem,
        Ecosystem::Deno | Ecosystem::Go | Ecosystem::Npm | Ecosystem::Ruby
    )
}

const fn records_registries(ecosystem: Ecosystem) -> bool {
    match ecosystem {
        Ecosystem::Cargo
        | Ecosystem::Composer
        | Ecosystem::Deno
        | Ecosystem::Go
        | Ecosystem::Hex
        | Ecosystem::Julia
        | Ecosystem::Maven
        | Ecosystem::Npm
        | Ecosystem::Nuget
        | Ecosystem::Pub
        | Ecosystem::Ruby
        | Ecosystem::Terraform
        | Ecosystem::Uv => true,
        Ecosystem::Ansible
        | Ecosystem::Apt
        | Ecosystem::Bazel
        | Ecosystem::Bicep
        | Ecosystem::Cabal
        | Ecosystem::Cpan
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::PowerShell
        | Ecosystem::SwiftPm
        | Ecosystem::Zig => false,
    }
}
