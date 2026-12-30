use super::file_checks::in_dir;
use super::types::{DependencySet, DependencySetsError, RepoHub};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_ecosystems::{Ecosystem, is_manifest_path, name_matches};
use dx_module_bazel::identity;

const APT_PACKAGE_CHARSET: &str = "apt package names use [a-z0-9+.:-] only";

const BAZEL_PACKAGE_CHARSET: &str = "bazel module names use [A-Za-z0-9_.-] only";

const CPAN_PACKAGE_CHARSET: &str = "cpan module names are words joined by '::'";

const BICEP_PACKAGE_CHARSET: &str =
    "bicep module names use [A-Za-z0-9_.:-] segments joined by '/' only";

const TERRAFORM_PACKAGE_CHARSET: &str =
    "terraform provider names use [A-Za-z0-9_.:-] segments joined by '/' only";

const COMPOSER_PACKAGE_CHARSET: &str = "Composer package names look like vendor/name";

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

pub(super) fn pattern_matches(pattern: &str, name: &str) -> bool {
    name_matches(pattern, name) && pattern.strip_prefix('*') != Some(name)
}

pub(super) fn beside(file: &str, name: &str) -> String {
    in_dir(&manifest_dir(&[file.to_owned()]), name)
}

pub(super) fn hub_set(
    name: &str,
    ecosystem: Ecosystem,
    manifests: Vec<String>,
    locks: Vec<String>,
) -> Result<DependencySet, DependencySetsError> {
    let set = DependencySet {
        ecosystem,
        hub: RepoHub::default(),
        locks,
        manifests,
        name: name.to_owned(),
        repository: ecosystem.uses_repository().then(|| name.to_owned()),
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
            || (pattern_matches(set.ecosystem.manifest_pattern(), file)
                && is_manifest_path(set.ecosystem.manifest_pattern(), manifest))
            || is_manifest_path(set.ecosystem.manifest_name(), manifest)
            || dx_families::hub(set.ecosystem.name()).is_some_and(|hub| {
                hub.sources
                    .iter()
                    .any(|source| pattern_matches(source, file))
            });
        if !allowed {
            return Err(DependencySetsError::InvalidManifest {
                ecosystem: set.ecosystem.name(),
                name: name.clone(),
                path: manifest.clone(),
                want: set.ecosystem.manifest_name(),
            });
        }
    }
    if set.ecosystem == Ecosystem::Npm {
        let want = set.ecosystem.lockfile();
        if let Some(lock) = set
            .locks
            .iter()
            .find(|lock| lock.rsplit('/').next() != Some(want))
        {
            return Err(DependencySetsError::InvalidLock {
                name: name.clone(),
                path: lock.clone(),
                want,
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
    path.contains('\\')
        || dx_path::drive_prefix(path)
        || dx_path_core::join_relative("", path).is_none()
}

pub(super) fn manifest_dir(manifests: &[String]) -> String {
    let first = manifests.first().map_or("", String::as_str);
    match dx_ecosystems::set_folder(first) {
        "" => ".".to_owned(),
        dir => dir.to_owned(),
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
        let written = set
            .manifests
            .iter()
            .filter(|_| set.ecosystem != Ecosystem::Apt);
        for path in written.chain(&set.locks) {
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
        Ecosystem::Npm | Ecosystem::Deno => {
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
        Ecosystem::Composer => {
            let part = |part: &str| {
                part.starts_with(|first: char| first.is_ascii_alphanumeric())
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
            };
            match package.split_once('/') {
                Some((vendor, name)) if part(vendor) && part(name) => Ok(()),
                _ => Err(COMPOSER_PACKAGE_CHARSET),
            }
        }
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
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible => charset_package(ecosystem, package),
        Ecosystem::Apt => apt_package(package),
        Ecosystem::Bicep => path_package(package, BICEP_PACKAGE_CHARSET),
        Ecosystem::Terraform => path_package(package, TERRAFORM_PACKAGE_CHARSET),
    }
}

fn apt_package(package: &str) -> Result<(), &'static str> {
    let is_name = !package.is_empty()
        && package.chars().all(|char| {
            char.is_ascii_lowercase()
                || char.is_ascii_digit()
                || matches!(char, '+' | '.' | '-' | ':')
        });
    if is_name {
        Ok(())
    } else {
        Err(APT_PACKAGE_CHARSET)
    }
}

fn path_package(package: &str, charset: &'static str) -> Result<(), &'static str> {
    let is_segment = |segment: &str| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || matches!(char, '_' | '.' | '-' | ':'))
    };
    if package.split('/').all(is_segment) {
        Ok(())
    } else {
        Err(charset)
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
        | Ecosystem::Deno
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
        | Ecosystem::Bicep
        | Ecosystem::Apt
        | Ecosystem::Terraform => UV_PACKAGE_CHARSET,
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
