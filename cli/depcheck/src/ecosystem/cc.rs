use alloc::collections::BTreeMap;
use serde_json::Value;
use std::path::Path;

use crate::toml_util::{toml_bool, toml_string};
use crate::{DepInfo, DepcheckError};

use super::{keyed_strings, lock_json, manifest_json, normalize_snake};

pub(crate) const VCPKG: &str = "vcpkg";

pub(crate) fn vcpkg_declares(path: &Path) -> Result<bool, DepcheckError> {
    let data = manifest_json(path)?;
    let lists_any = |owner: &Value| {
        owner
            .get("dependencies")
            .and_then(Value::as_array)
            .is_some_and(|found| !found.is_empty())
    };
    Ok(lists_any(&data)
        || data
            .get("features")
            .and_then(Value::as_object)
            .is_some_and(|features| features.values().any(lists_any)))
}

#[inline]
pub fn parse_cc_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let data: toml::Value = toml::from_str(&text).map_err(DepcheckError::manifest_toml(&text))?;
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

#[inline]
pub fn parse_cc_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(keyed_strings(
        &lock_json(path)?,
        "packages",
        "version",
        normalize_snake,
    ))
}

#[inline]
#[must_use]
pub fn parse_cc_lock_sha(path: &Path) -> BTreeMap<String, String> {
    lock_json(path)
        .map(|data| keyed_strings(&data, "packages", "sha256", normalize_snake))
        .unwrap_or_default()
}
