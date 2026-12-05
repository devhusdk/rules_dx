//! Dependency parsing for the ansible ecosystem.

use alloc::collections::BTreeMap;
use std::fs;
use std::path::Path;
use yaml_serde::Value as Yaml;

use crate::{DepInfo, DepcheckError};

use super::put;

const fn manifest_error(message: String) -> DepcheckError {
    DepcheckError::ManifestParse(message)
}

/// Parses the ansible manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_ansible_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let root: Yaml = yaml_serde::from_str(&text)
        .map_err(|error| manifest_error(format!("invalid {}: {error}", path.display())))?;
    let Some(collections) = root.get("collections").filter(|value| !value.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let entries = collections
        .as_sequence()
        .ok_or_else(|| manifest_error("collections must be a list".to_owned()))?;
    let mut deps = BTreeMap::new();
    for entry in entries {
        let (name, version) = if let Some(label) = entry.as_str() {
            (label, None)
        } else if entry.is_mapping() {
            (
                entry
                    .get("name")
                    .and_then(Yaml::as_str)
                    .ok_or_else(|| manifest_error("a collection entry has no name".to_owned()))?,
                entry.get("version").and_then(Yaml::as_str),
            )
        } else {
            return Err(manifest_error(
                "a collection entry is neither a name nor a mapping".to_owned(),
            ));
        };
        let spec = version.map_or("", str::trim);
        put(
            &mut deps,
            name.to_owned(),
            DepInfo {
                category: "prod".to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: name.to_owned(),
                sha256: String::new(),
                spec: if spec.is_empty() { "*" } else { spec }.to_owned(),
            },
        );
    }
    Ok(deps)
}

/// Parses the ansible lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_ansible_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(super::lock_packages(path)?
        .into_iter()
        .filter_map(|(name, version)| Some((name, version?)))
        .collect())
}
