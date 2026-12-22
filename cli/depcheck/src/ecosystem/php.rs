use alloc::collections::BTreeMap;
use serde_json::Value;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{lock_json, manifest_json, normalize_lower, put};

#[inline]
pub fn parse_php_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = manifest_json(path)?;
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
                    category: category.to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.clone(),
                    sha256: String::new(),
                    spec: spec.to_owned(),
                },
            );
        }
    }
    Ok(deps)
}

#[inline]
pub fn parse_php_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let data = lock_json(path)?;
    let mut pkgs = BTreeMap::new();
    for field in ["packages", "packages-dev"] {
        let Some(list) = data.get(field).and_then(Value::as_array) else {
            continue;
        };
        for pkg in list {
            let (Some(name), Some(tag)) = (
                pkg.get("name").and_then(Value::as_str),
                pkg.get("version").and_then(Value::as_str),
            ) else {
                continue;
            };
            let version = tag.strip_prefix('v').unwrap_or(tag);
            let _previous = pkgs.insert(normalize_lower(name), version.to_owned());
        }
    }
    Ok(pkgs)
}
