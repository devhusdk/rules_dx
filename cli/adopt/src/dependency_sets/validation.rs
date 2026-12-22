use super::MODULE_BAZEL;
use super::file_checks::in_dir;
use super::types::{DependencySet, DependencySetsError};
use alloc::collections::{BTreeMap, BTreeSet};
use core::slice;
use dx_ecosystems::Ecosystem;
use dx_module_bazel::identity;
use std::path::Component;
use std::path::Path;

const BAZEL_PACKAGE_CHARSET: &str = "bazel module names use [A-Za-z0-9_.-] only";

const CPAN_PACKAGE_CHARSET: &str = "cpan module names are words joined by '::'";

const UV_PACKAGE_CHARSET: &str = "uv package names use [A-Za-z0-9_.-] only";

pub(super) const RUBY_PACKAGE_CHARSET: &str = "gem names use [A-Za-z0-9_.-] only";

const LUAROCKS_PACKAGE_CHARSET: &str = "LuaRocks rock names use [A-Za-z0-9_.-] only";

pub(super) const POWERSHELL_PACKAGE_CHARSET: &str =
    "PowerShell module names use [A-Za-z0-9_.-] only";

pub(super) const CARGO_PACKAGE_CHARSET: &str =
    "crate names start alphanumerically and use [A-Za-z0-9_-] only";

pub(super) const MAVEN_PACKAGE_CHARSET: &str =
    "maven packages are group:artifact with [A-Za-z0-9_.-] parts";

pub(super) const NUGET_PACKAGE_CHARSET: &str = "nuget package ids use [A-Za-z0-9._-] only";

const NPM_PACKAGE_CHARSET: &str =
    "npm package names are [@scope/]name with lowercase [a-z0-9._-] parts";

pub(super) fn beside(file: &str, name: &str) -> String {
    in_dir(&manifest_dir(&[file.to_owned()]), name)
}

pub(super) fn hub_set(
    name: &str,
    ecosystem: Ecosystem,
    manifests: Vec<String>,
    locks: Vec<String>,
) -> Result<DependencySet, DependencySetsError> {
    let mut scopes = BTreeSet::new();
    for file in manifests.iter().chain(&locks) {
        if file != MODULE_BAZEL {
            let _inserted_6 = scopes.insert(manifest_dir(slice::from_ref(file)));
        }
    }
    let set = DependencySet {
        ecosystem,
        locks,
        manifests,
        name: name.to_owned(),
        repository: ecosystem.uses_repository().then(|| name.to_owned()),
        scopes: scopes.into_iter().collect(),
        unread: None,
    };
    validate_set(&set)?;
    Ok(set)
}

fn validate_set(set: &DependencySet) -> Result<(), DependencySetsError> {
    let name = &set.name;
    if !valid_name(name) {
        return Err(DependencySetsError::InvalidName { name: name.clone() });
    }
    for path in set.manifests.iter().chain(&set.locks) {
        if path.is_empty() || escapes_workspace(path) {
            return Err(DependencySetsError::EscapingPath {
                name: name.clone(),
                path: path.clone(),
            });
        }
    }
    for manifest in &set.manifests {
        let file = manifest.rsplit('/').next().unwrap_or(manifest);
        let allowed = set.ecosystem.alt_manifests().iter().any(|alt| alt == file)
            || (set.ecosystem == Ecosystem::Opam
                && Path::new(file)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("opam"))
                && file != ".opam");
        if file != set.ecosystem.manifest_name() && !allowed {
            return Err(DependencySetsError::InvalidManifest {
                ecosystem: set.ecosystem.name(),
                name: name.clone(),
                path: manifest.clone(),
                want: set.ecosystem.manifest_name(),
            });
        }
    }
    if let Some(repository) = set.repository.as_ref()
        && !valid_repository(repository)
    {
        return Err(DependencySetsError::InvalidRepository {
            name: name.clone(),
            repository: repository.clone(),
        });
    }
    Ok(())
}

fn valid_repository(repository: &str) -> bool {
    let mut chars = repository.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '.' || char == '-')
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    for char in chars {
        if !(char.is_ascii_alphanumeric() || char == '_' || char == '.' || char == '-') {
            return false;
        }
    }
    true
}

fn escapes_workspace(path: &str) -> bool {
    if path.contains('\\') || path.starts_with('/') || has_drive_prefix(path) {
        return true;
    }
    if Path::new(path)
        .components()
        .any(|component| matches!(component, Component::Prefix(_) | Component::RootDir))
    {
        return true;
    }
    let mut depth = 0i32;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                depth = depth.saturating_sub(1i32);
                if depth < 0i32 {
                    return true;
                }
            }
            _ => depth = depth.saturating_add(1i32),
        }
    }
    false
}

const fn has_drive_prefix(path: &str) -> bool {
    matches!(path.as_bytes(), &[first, b':', ..] if first.is_ascii_alphabetic())
}

pub(super) fn manifest_dir(manifests: &[String]) -> String {
    let first = manifests.first().map_or("", String::as_str);
    match first.rsplit_once('/') {
        Some((dir, _)) => dir.to_owned(),
        None => ".".to_owned(),
    }
}

pub(super) fn check_conflicts(sets: &[DependencySet]) -> Result<(), DependencySetsError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for set in sets {
        if !seen.insert(set.name.as_str()) {
            return Err(DependencySetsError::DuplicateName {
                name: set.name.clone(),
            });
        }
    }
    let mut writers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for set in sets {
        let manifests: &[String] = if set.ecosystem.shared_manifest() {
            &[]
        } else {
            &set.manifests
        };
        for path in manifests.iter().chain(set.locks.iter()) {
            writers
                .entry(path.as_str())
                .or_default()
                .push(set.name.as_str());
        }
    }
    for (path, mut names) in writers {
        names.sort_unstable();
        names.dedup();
        if names.len() > 1 {
            return Err(DependencySetsError::ConflictingOwnership {
                names: names.join(", "),
                path: path.to_owned(),
            });
        }
    }
    Ok(())
}

fn npm_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with('.')
        && !part.starts_with('_')
        && part.chars().all(|char| {
            char.is_ascii_lowercase()
                || char.is_ascii_digit()
                || char == '.'
                || char == '_'
                || char == '-'
        })
}

pub(super) fn validate_package(ecosystem: Ecosystem, package: &str) -> Result<(), &'static str> {
    match ecosystem {
        Ecosystem::Npm => {
            let valid = package.strip_prefix('@').map_or_else(
                || npm_part(package),
                |scoped| {
                    scoped
                        .split_once('/')
                        .is_some_and(|(scope, name)| npm_part(scope) && npm_part(name))
                },
            );
            if valid {
                Ok(())
            } else {
                Err(NPM_PACKAGE_CHARSET)
            }
        }
        Ecosystem::Cargo => {
            if package
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphanumeric())
                && package
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || char == '_' || char == '-')
            {
                Ok(())
            } else {
                Err(CARGO_PACKAGE_CHARSET)
            }
        }
        Ecosystem::Maven => {
            let part = |part: &str| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-')
            };
            match package.split_once(':') {
                Some((group, artifact)) if part(group) && part(artifact) => Ok(()),
                _ => Err(MAVEN_PACKAGE_CHARSET),
            }
        }
        Ecosystem::Go => identity::validate_go(package),
        Ecosystem::Cpan => {
            let word = |part: &str| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            };
            if package.split("::").all(word) {
                Ok(())
            } else {
                Err(CPAN_PACKAGE_CHARSET)
            }
        }
        Ecosystem::Uv
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Nuget
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => charset_package(ecosystem, package),
    }
}

fn charset_package(ecosystem: Ecosystem, package: &str) -> Result<(), &'static str> {
    let charset = match ecosystem {
        Ecosystem::Nuget => NUGET_PACKAGE_CHARSET,
        Ecosystem::Bazel => BAZEL_PACKAGE_CHARSET,
        Ecosystem::Ruby => RUBY_PACKAGE_CHARSET,
        Ecosystem::PowerShell => POWERSHELL_PACKAGE_CHARSET,
        Ecosystem::LuaRocks => LUAROCKS_PACKAGE_CHARSET,
        Ecosystem::Uv
        | Ecosystem::Npm
        | Ecosystem::Cargo
        | Ecosystem::Maven
        | Ecosystem::Go
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => UV_PACKAGE_CHARSET,
    };
    if package.is_empty() {
        return Err(charset);
    }
    for char in package.chars() {
        if !(char.is_ascii_alphanumeric() || char == '_' || char == '.' || char == '-') {
            return Err(charset);
        }
    }
    Ok(())
}
