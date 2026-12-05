//! Dependency parsing for the fortran ecosystem.

use alloc::collections::BTreeMap;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use crate::toml_util::parse_toml_file;

use super::{normalize_lower, put};

/// Parses the fortran manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_fortran_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps = BTreeMap::new();
    for (table, category) in [("dependencies", "prod"), ("dev-dependencies", "dev")] {
        let Some(entries) = data.get(table).and_then(|found| found.as_table()) else {
            continue;
        };
        for (name, value) in entries {
            let spec = value
                .as_str()
                .or_else(|| value.get("version")?.as_str())
                .filter(|text| !text.trim().is_empty())
                .unwrap_or("*");
            put(
                &mut deps,
                normalize_lower(name),
                DepInfo {
                    category: category.to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.clone(),
                    sha256: String::new(),
                    spec: spec.trim().to_owned(),
                },
            );
        }
    }
    Ok(deps)
}

/// Parses the fortran lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_fortran_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(super::lock_packages(path)?
        .into_iter()
        .map(|(name, version)| {
            (
                normalize_lower(&name),
                version.unwrap_or_else(|| "0".to_owned()),
            )
        })
        .collect())
}
