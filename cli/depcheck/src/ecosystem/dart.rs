//! Dependency parsing for the dart ecosystem.

use alloc::collections::BTreeMap;
use std::fs;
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

/// Parses the pubspec at `path`, counting SDK dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_dart_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    manifest_deps(path, true)
}

/// Parses the pubspec at `path`, leaving out SDK dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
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
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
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

fn lock_entries(path: &Path) -> Result<Vec<(String, String, String)>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let root: Yaml = yaml_serde::from_str(&text)
        .map_err(|error| DepcheckError::LockParse(format!("invalid pub lock: {error}")))?;
    let packages = root
        .get("packages")
        .and_then(Yaml::as_mapping)
        .ok_or_else(|| DepcheckError::LockParse("pub lock has no packages".to_owned()))?;
    let mut out = Vec::new();
    for (key, detail) in packages {
        let field = |field_name: &str| {
            detail
                .get(field_name)
                .and_then(Yaml::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let Some(name) = key.as_str() else {
            return Err(DepcheckError::LockParse(
                "pub lock package name is not a string".to_owned(),
            ));
        };
        out.push((normalize_lower(name), field("version"), field("source")));
    }
    Ok(out)
}

/// Parses the pubspec lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_dart_lock(path: &Path) -> Result<LockVersions, DepcheckError> {
    let mut pkgs = LockVersions::new();
    for (name, version, _) in lock_entries(path)? {
        push_version(&mut pkgs, name, version);
    }
    Ok(pkgs)
}

/// Lists the hosted and git packages recorded in the pubspec lock file at `path`.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn lock_candidates(path: &Path) -> Result<Vec<String>, DepcheckError> {
    Ok(lock_entries(path)?
        .into_iter()
        .filter(|entry| entry.2 == "hosted" || entry.2 == "git")
        .map(|entry| entry.0)
        .collect())
}
