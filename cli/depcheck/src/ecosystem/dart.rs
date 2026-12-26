use alloc::collections::BTreeMap;
use dx_lockfiles::pubspec_lock::{self, Package, Source};
use std::path::Path;
use yaml_serde::Value as Yaml;

use crate::{DepInfo, DepcheckError, LockVersions};

use super::{normalize_lower, push_version, put};

const fn manifest_error(message: String) -> DepcheckError {
    DepcheckError::ManifestParse(message)
}

fn constraint(value: &Yaml) -> String {
    let text = value
        .as_str()
        .or_else(|| value.get("version").and_then(Yaml::as_str))
        .map_or("", str::trim);
    if text.is_empty() || text == "any" {
        "*".to_owned()
    } else {
        text.to_owned()
    }
}

#[inline]
pub fn parse_dart_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    manifest_deps(path, true)
}

#[inline]
pub fn parse_dart_manifest_packages(
    path: &Path,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    manifest_deps(path, false)
}

fn is_sdk(value: &Yaml) -> bool {
    value.get("sdk").is_some()
}

fn manifest_deps(path: &Path, with_sdk: bool) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let root: Yaml = yaml_serde::from_str(&text)
        .map_err(|error| manifest_error(format!("invalid pubspec manifest: {error}")))?;
    let mut deps = BTreeMap::new();
    for (section, category) in [("dependencies", "prod"), ("dev_dependencies", "dev")] {
        let Some(section_value) = root.get(section).filter(|found| !found.is_null()) else {
            continue;
        };
        let table = section_value
            .as_mapping()
            .ok_or_else(|| manifest_error(format!("{section} must be a mapping")))?;
        for (dep_key, value) in table {
            let Some(name) = dep_key.as_str() else {
                return Err(manifest_error(format!("{section} has a non-string name")));
            };
            if !with_sdk && is_sdk(value) {
                continue;
            }
            put(
                &mut deps,
                normalize_lower(name),
                DepInfo {
                    category: category.to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.to_owned(),
                    sha256: String::new(),
                    spec: constraint(value),
                },
            );
        }
    }
    Ok(deps)
}

fn locked_packages(path: &Path) -> Result<Vec<Package>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    pubspec_lock::packages(&text).map_err(DepcheckError::LockFile)
}

#[inline]
pub fn parse_dart_lock(path: &Path) -> Result<LockVersions, DepcheckError> {
    let mut pkgs = LockVersions::new();
    for package in locked_packages(path)? {
        push_version(&mut pkgs, normalize_lower(&package.name), package.version);
    }
    Ok(pkgs)
}

#[inline]
pub fn lock_candidates(path: &Path) -> Result<Vec<String>, DepcheckError> {
    Ok(locked_packages(path)?
        .into_iter()
        .filter(|package| matches!(package.source, Source::Git(_) | Source::Hosted(_)))
        .map(|package| normalize_lower(&package.name))
        .collect())
}
