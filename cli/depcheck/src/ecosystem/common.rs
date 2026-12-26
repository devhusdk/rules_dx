use alloc::collections::BTreeMap;
use std::path::Path;

use dx_lockfiles::hub;
use serde_json::Value;

use crate::{DepInfo, DepcheckError, LockVersions};

pub(crate) fn manifest_text(path: &Path) -> Result<String, DepcheckError> {
    dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)
}

pub(crate) fn manifest_json(text: &str) -> Result<Value, DepcheckError> {
    serde_json::from_str(text).map_err(DepcheckError::ManifestJson)
}

pub(crate) fn manifest_section<'data>(
    data: &'data Value,
    field: &str,
) -> Result<Option<&'data serde_json::Map<String, Value>>, DepcheckError> {
    let Some(section) = data.get(field).filter(|found| !found.is_null()) else {
        return Ok(None);
    };
    section
        .as_object()
        .map(Some)
        .ok_or_else(|| wrong_shape(field, "an object"))
}

pub(crate) fn wrong_shape(field: &str, want: &str) -> DepcheckError {
    DepcheckError::ManifestParse(format!("{field} must be {want}"))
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
