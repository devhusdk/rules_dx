//! Dependency parsing for the rust ecosystem.

use alloc::collections::BTreeMap;
use std::fs;
use std::path::Path;

use toml::Value;
use toml::map::Map;

use crate::toml_util::{parse_toml_file, toml_bool, toml_string};
use crate::{DepInfo, DepcheckError, LockVersions};

use super::{normalize_lower, put};

fn package_name(table: &Map<String, Value>) -> String {
    table
        .get("package")
        .and_then(toml_string)
        .unwrap_or_default()
        .to_lowercase()
}

/// Parses the rust manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_rust_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps = BTreeMap::new();
    for (cat, key) in [
        ("prod", "dependencies"),
        ("dev", "dev-dependencies"),
        ("build", "build-dependencies"),
    ] {
        if let Some(tbl) = data.get(key).and_then(|found| found.as_table()) {
            for (name, val) in tbl {
                let (spec, optional, package) = match *val {
                    Value::String(ref text) => (text.clone(), false, String::new()),
                    Value::Table(ref entry) => {
                        let spec = entry
                            .get("version")
                            .and_then(toml_string)
                            .unwrap_or_else(|| "*".to_owned());
                        let optional = entry.get("optional").is_some_and(toml_bool);
                        (spec, optional, package_name(entry))
                    }
                    Value::Integer(_)
                    | Value::Float(_)
                    | Value::Boolean(_)
                    | Value::Datetime(_)
                    | Value::Array(_) => ("*".to_owned(), false, String::new()),
                };
                put(
                    &mut deps,
                    normalize_lower(name),
                    DepInfo {
                        spec,
                        category: cat.to_owned(),
                        optional,
                        platform: false,
                        raw: name.clone(),
                        peer: false,
                        sha256: String::new(),
                        package,
                    },
                );
            }
        }
    }
    if let Some(target) = data.get("target").and_then(|found| found.as_table()) {
        for tval in target.values() {
            let Some(tmap) = tval.as_table() else {
                continue;
            };
            for sub in ["dependencies", "dev-dependencies", "build-dependencies"] {
                let Some(tbl) = tmap.get(sub).and_then(|found| found.as_table()) else {
                    continue;
                };
                let cat = if sub == "dependencies" {
                    "prod"
                } else if sub.starts_with("dev") {
                    "dev"
                } else {
                    "build"
                };
                for (name, val) in tbl {
                    let (spec, package) = match *val {
                        Value::String(ref text) => (text.clone(), String::new()),
                        Value::Table(ref entry) => (
                            entry
                                .get("version")
                                .and_then(toml_string)
                                .unwrap_or_else(|| "*".to_owned()),
                            package_name(entry),
                        ),
                        Value::Integer(_)
                        | Value::Float(_)
                        | Value::Boolean(_)
                        | Value::Datetime(_)
                        | Value::Array(_) => ("*".to_owned(), String::new()),
                    };
                    put(
                        &mut deps,
                        normalize_lower(name),
                        DepInfo {
                            spec,
                            category: cat.to_owned(),
                            optional: false,
                            platform: true,
                            raw: name.clone(),
                            peer: false,
                            sha256: String::new(),
                            package,
                        },
                    );
                }
            }
        }
    }
    Ok(deps)
}

/// Parses the rust lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_rust_lock(path: &Path) -> Result<LockVersions, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = toml::from_str(&text).map_err(DepcheckError::LockToml)?;
    let mut pkgs = LockVersions::new();
    if let Some(list) = data.get("package").and_then(|found| found.as_array()) {
        for item in list {
            let name = normalize_lower(&item.get("name").and_then(toml_string).unwrap_or_default());
            let ver = item
                .get("version")
                .and_then(toml_string)
                .unwrap_or_default();
            if !name.is_empty() {
                super::push_version(&mut pkgs, name, ver);
            }
        }
    }
    Ok(pkgs)
}
