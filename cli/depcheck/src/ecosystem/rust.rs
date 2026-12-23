use alloc::collections::BTreeMap;
use core::iter;
use dx_lockfiles::cargo::{self, Package};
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

pub(crate) fn declares(path: &Path) -> Result<bool, DepcheckError> {
    let data = parse_toml_file(path)?;
    let targets = data
        .get("target")
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(Map::values);
    let is_local = |dep: &Value| {
        dep.get("path").is_some() || dep.get("workspace").and_then(Value::as_bool) == Some(true)
    };
    Ok(iter::once(&data)
        .chain(data.get("workspace"))
        .chain(targets)
        .flat_map(|table| {
            ["dependencies", "dev-dependencies", "build-dependencies"]
                .into_iter()
                .filter_map(|key| table.get(key).and_then(Value::as_table))
        })
        .flat_map(Map::values)
        .any(|dep| !is_local(dep)))
}

#[inline]
pub fn parse_rust_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps = BTreeMap::new();
    for (cat, key) in [
        ("prod", "dependencies"),
        ("dev", "dev-dependencies"),
        ("build", "build-dependencies"),
    ] {
        if let Some(tbl) = data.get(key).and_then(Value::as_table) {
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
                        category: cat.to_owned(),
                        optional,
                        package,
                        peer: false,
                        platform: false,
                        raw: name.clone(),
                        sha256: String::new(),
                        spec,
                    },
                );
            }
        }
    }
    if let Some(target) = data.get("target").and_then(Value::as_table) {
        for tval in target.values() {
            let Some(tmap) = tval.as_table() else {
                continue;
            };
            for sub in ["dependencies", "dev-dependencies", "build-dependencies"] {
                let Some(tbl) = tmap.get(sub).and_then(Value::as_table) else {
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
                            category: cat.to_owned(),
                            optional: false,
                            package,
                            peer: false,
                            platform: true,
                            raw: name.clone(),
                            sha256: String::new(),
                            spec,
                        },
                    );
                }
            }
        }
    }
    Ok(deps)
}

pub(crate) fn locked_packages(path: &Path) -> Result<Vec<Package>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    cargo::packages(&text).map_err(DepcheckError::LockFile)
}

#[inline]
pub fn parse_rust_lock(path: &Path) -> Result<LockVersions, DepcheckError> {
    let mut pkgs = LockVersions::new();
    for package in locked_packages(path)? {
        super::push_version(&mut pkgs, normalize_lower(&package.name), package.version);
    }
    Ok(pkgs)
}
