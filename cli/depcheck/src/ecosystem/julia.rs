//! Dependency parsing for the julia ecosystem.

use alloc::collections::BTreeMap;
use std::path::Path;

use crate::toml_util::parse_toml_file;
use crate::{DepInfo, DepcheckError};

use super::put;

/// Parses the julia manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_julia_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps = BTreeMap::new();
    for (category, optional, key) in [
        ("prod", false, "deps"),
        ("prod", true, "weakdeps"),
        ("dev", false, "extras"),
    ] {
        let Some(table) = data.get(key).and_then(|found| found.as_table()) else {
            continue;
        };
        for name in table.keys() {
            if deps.contains_key(name) {
                continue;
            }
            put(
                &mut deps,
                name.clone(),
                DepInfo {
                    category: category.to_owned(),
                    optional,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.clone(),
                    sha256: String::new(),
                    spec: "*".to_owned(),
                },
            );
        }
    }
    Ok(deps)
}

/// Parses the julia lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_julia_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut locked = BTreeMap::new();
    let Some(packages) = data
        .get("deps")
        .and_then(|found| found.as_table())
        .or_else(|| data.as_table())
    else {
        return Ok(locked);
    };
    for (name, value) in packages {
        let Some(entries) = value.as_array() else {
            continue;
        };
        let version = entries
            .iter()
            .find_map(|entry| entry.get("version")?.as_str())
            .unwrap_or("stdlib");
        let _previous = locked.insert(name.clone(), version.to_owned());
    }
    Ok(locked)
}
