//! Dependency parsing for the php ecosystem.

use alloc::collections::BTreeMap;
use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

/// Parses the php manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_php_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::ManifestJson)?;
    let mut deps = BTreeMap::new();
    for (field, category) in [("require", "prod"), ("require-dev", "dev")] {
        let Some(section) = data.get(field) else {
            continue;
        };
        let map = section
            .as_object()
            .ok_or_else(|| DepcheckError::ManifestParse(format!("{field} must be an object")))?;
        for (name, constraint) in map {
            if name == "php" || name.starts_with("ext-") || name.starts_with("lib-") {
                continue;
            }
            let spec = constraint.as_str().ok_or_else(|| {
                DepcheckError::ManifestParse(format!("{field}.{name} must be a string"))
            })?;
            put(
                &mut deps,
                normalize_lower(name),
                DepInfo {
                    spec: spec.to_owned(),
                    category: category.to_owned(),
                    optional: false,
                    platform: false,
                    raw: name.clone(),
                    peer: false,
                    sha256: String::new(),
                    package: String::new(),
                },
            );
        }
    }
    Ok(deps)
}

/// Parses the php lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_php_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    let mut pkgs = BTreeMap::new();
    for field in ["packages", "packages-dev"] {
        let Some(list) = data.get(field).and_then(|found| found.as_array()) else {
            continue;
        };
        for pkg in list {
            let (Some(name), Some(tag)) = (
                pkg.get("name").and_then(|found| found.as_str()),
                pkg.get("version").and_then(|found| found.as_str()),
            ) else {
                continue;
            };
            let version = tag.strip_prefix('v').unwrap_or(tag);
            let _previous = pkgs.insert(normalize_lower(name), version.to_owned());
        }
    }
    Ok(pkgs)
}
