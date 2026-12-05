//! Dependency parsing for the cc ecosystem.

use alloc::collections::BTreeMap;
use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::toml_util::{toml_bool, toml_string};
use crate::{DepInfo, DepcheckError};

use super::normalize_snake;

/// Parses the cc manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_cc_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let data: toml::Value = toml::from_str(&text).map_err(DepcheckError::ManifestToml)?;
    let mut deps = BTreeMap::new();
    let items = data
        .get("dep")
        .and_then(|found| found.as_array())
        .cloned()
        .unwrap_or_default();
    for item in items {
        let name = item
            .get("name")
            .and_then(toml_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let ver = item
            .get("version")
            .and_then(toml_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let sha = item
            .get("sha256")
            .and_then(toml_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if name.is_empty() {
            return Err(DepcheckError::CcEntry);
        }
        let scope = item
            .get("scope")
            .and_then(toml_string)
            .unwrap_or_else(|| "prod".to_owned())
            .trim()
            .to_lowercase();
        let category = if scope == "test" || scope == "dev" {
            "dev"
        } else {
            "prod"
        };
        let _previous = deps.insert(
            normalize_snake(&name),
            DepInfo {
                category: category.to_owned(),
                optional: item.get("optional").is_some_and(toml_bool),
                package: String::new(),
                peer: false,
                platform: item.get("platform").is_some_and(toml_bool),
                raw: name,
                sha256: sha,
                spec: if ver.is_empty() { "*".to_owned() } else { ver },
            },
        );
    }
    Ok(deps)
}

/// Parses the cc lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_cc_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    let mut pkgs = BTreeMap::new();
    if let Some(map) = data.get("packages").and_then(|found| found.as_object()) {
        for (name, info) in map {
            let ver = info
                .get("version")
                .and_then(|found| found.as_str())
                .unwrap_or("")
                .to_owned();
            let _previous = pkgs.insert(normalize_snake(name), ver);
        }
    }
    Ok(pkgs)
}

/// Reads the `sha256` recorded for each package in the cc lock file at `path`.
///
/// The map is empty when the file cannot be read or decoded.
#[inline]
#[must_use]
pub fn parse_cc_lock_sha(path: &Path) -> BTreeMap<String, String> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(data): Result<Value, _> = serde_json::from_str(&text) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    if let Some(map) = data.get("packages").and_then(|found| found.as_object()) {
        for (name, info) in map {
            let sha = info
                .get("sha256")
                .and_then(|found| found.as_str())
                .unwrap_or("")
                .to_owned();
            let _previous = out.insert(normalize_snake(name), sha);
        }
    }
    out
}
