//! Helpers shared by the per-ecosystem parsers.

use alloc::collections::BTreeMap;
use std::{fs, path::Path};

use regex::Regex;
use serde_json::Value;

use crate::{DepInfo, DepcheckError, LockVersions};

/// Reads `name`/`version` pairs from a lock file whose `packages` array lists them.
pub(crate) fn lock_packages(path: &Path) -> Result<Vec<(String, Option<String>)>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    Ok(data
        .get("packages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|package| {
            let name = package.get("name")?.as_str()?.to_owned();
            let version = package
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_owned);
            Some((name, version))
        })
        .collect())
}

/// Lowercases a package name.
#[inline]
#[must_use]
pub fn normalize_lower(name: &str) -> String {
    name.to_lowercase()
}

/// Lowercases a package name and turns dashes into underscores.
#[inline]
#[must_use]
pub fn normalize_snake(name: &str) -> String {
    name.to_lowercase().replace('-', "_")
}

/// Parses a lock file whose packages are indented `name (version)` lines.
///
/// # Errors
///
/// Returns [`DepcheckError::LockIo`] when the file cannot be read and
/// [`DepcheckError::LockRegex`] when the line pattern does not compile.
#[inline]
pub fn parse_paren_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let pattern =
        Regex::new(r"^    ([A-Za-z0-9_.\-]+) \(([^)]+)\)").map_err(DepcheckError::LockRegex)?;
    let mut pkgs = BTreeMap::new();
    for line in text.lines() {
        if let Some(caps) = pattern.captures(line) {
            let _previous = pkgs.insert(normalize_lower(&caps[1]), caps[2].trim().to_owned());
        }
    }
    Ok(pkgs)
}

/// Records `version` for `name` unless it is already listed.
pub(crate) fn push_version(pkgs: &mut LockVersions, name: String, version: String) {
    let versions = pkgs.entry(name).or_default();
    if !versions.contains(&version) {
        versions.push(version);
    }
}

/// Inserts `info` under `key` unless an existing entry has an equal or higher category rank.
pub(crate) fn put(deps: &mut BTreeMap<String, DepInfo>, key: String, info: DepInfo) {
    match deps.get(&key) {
        Some(old) if rank(&info.category) <= rank(&old.category) => {}
        _ => {
            let _previous = deps.insert(key, info);
        }
    }
}

fn rank(category: &str) -> u8 {
    match category {
        "prod" => 3,
        "build" => 2,
        _ => 1,
    }
}
