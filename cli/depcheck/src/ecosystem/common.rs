use alloc::collections::BTreeMap;
use std::path::Path;

use dx_lockfiles::hub;
use regex::Regex;
use serde_json::Value;

use crate::{DepInfo, DepcheckError, LockVersions};

pub(crate) fn manifest_json(path: &Path) -> Result<Value, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    serde_json::from_str(&text).map_err(DepcheckError::ManifestJson)
}

pub(crate) fn lock_json(path: &Path) -> Result<Value, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    serde_json::from_str(&text).map_err(DepcheckError::LockJson)
}

pub(crate) fn locked_versions(
    path: &Path,
    normalize: fn(&str) -> String,
) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(hub::packages(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .map(|package| (normalize(&package.name), package.version))
        .collect())
}

pub(crate) fn keyed_strings(
    data: &Value,
    table: &str,
    field: &str,
    normalize: fn(&str) -> String,
) -> BTreeMap<String, String> {
    data.get(table)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, entry)| {
            let text = entry.get(field).and_then(Value::as_str).unwrap_or("");
            (normalize(name), text.to_owned())
        })
        .collect()
}

#[inline]
#[must_use]
pub fn normalize_lower(name: &str) -> String {
    name.to_lowercase()
}

#[inline]
#[must_use]
pub fn normalize_snake(name: &str) -> String {
    name.to_lowercase().replace('-', "_")
}

#[inline]
pub fn parse_paren_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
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

pub(crate) fn push_version(pkgs: &mut LockVersions, name: String, version: String) {
    let versions = pkgs.entry(name).or_default();
    if !versions.contains(&version) {
        versions.push(version);
    }
}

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
