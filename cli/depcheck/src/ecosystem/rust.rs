use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use dx_lockfiles::cargo::{self, Package};
use std::path::Path;

use toml::Value;
use toml::map::Map;

use crate::toml_util::{parse_toml, toml_bool, toml_string};
use crate::{DepInfo, DepcheckError, LockVersions, Origin};

use super::{manifest_text, normalize_lower, put};

const TABLES: [(&str, &str); 3] = [
    ("prod", "dependencies"),
    ("dev", "dev-dependencies"),
    ("build", "build-dependencies"),
];

fn dependency_tables(data: &Value) -> impl Iterator<Item = &Map<String, Value>> {
    let targets = data
        .get("target")
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(Map::values);
    iter::once(data).chain(targets).flat_map(|table| {
        TABLES
            .into_iter()
            .filter_map(|(_, key)| table.get(key).and_then(Value::as_table))
    })
}

fn origin(dep: &Value) -> Origin {
    if dep.get("path").is_some() {
        Origin::Path
    } else if dep.get("workspace").and_then(Value::as_bool) == Some(true) {
        Origin::Workspace
    } else {
        Origin::Registry
    }
}

fn package(dep: &Value) -> String {
    dep.get("package")
        .and_then(toml_string)
        .unwrap_or_default()
        .to_lowercase()
}

pub(crate) fn declares(path: &Path) -> Result<bool, DepcheckError> {
    let data = parse_toml(&manifest_text(path)?)?;
    Ok(dependency_tables(&data)
        .chain(
            data.get("workspace")
                .into_iter()
                .flat_map(dependency_tables),
        )
        .flat_map(Map::values)
        .any(|dep| origin(dep) == Origin::Registry))
}

pub(crate) fn origins(data: &Value) -> BTreeMap<String, Origin> {
    let mut found: BTreeMap<String, Origin> = BTreeMap::new();
    for (name, dep) in dependency_tables(data).flatten() {
        let dep_origin = origin(dep);
        let kept = found.entry(normalize_lower(name)).or_insert(dep_origin);
        if *kept == Origin::Registry {
            *kept = dep_origin;
        }
    }
    found
}

fn has_features(dep: &Value) -> bool {
    dep.get("features")
        .and_then(Value::as_array)
        .is_some_and(|features| !features.is_empty())
}

pub(crate) fn featured(data: &Value) -> BTreeSet<String> {
    dependency_tables(data)
        .flatten()
        .filter(|(_, dep)| has_features(dep))
        .map(|(name, _)| normalize_lower(name))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCrate {
    pub has_features: bool,
    pub is_path: bool,
    pub package: String,
}

#[inline]
pub fn workspace_crates(path: &Path) -> Result<BTreeMap<String, WorkspaceCrate>, DepcheckError> {
    let data = parse_toml(&manifest_text(path)?)?;
    Ok(data
        .get("workspace")
        .and_then(|workspace| workspace.get("dependencies"))
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
        .map(|(name, dep)| {
            let renamed = package(dep);
            let entry = WorkspaceCrate {
                has_features: has_features(dep),
                is_path: origin(dep) == Origin::Path,
                package: if renamed.is_empty() {
                    name.clone()
                } else {
                    renamed
                },
            };
            (name.clone(), entry)
        })
        .collect())
}

fn put_tables(deps: &mut BTreeMap<String, DepInfo>, data: &Value, platform: bool) {
    for (category, key) in TABLES {
        for (name, value) in data
            .get(key)
            .and_then(Value::as_table)
            .into_iter()
            .flatten()
        {
            put(
                deps,
                normalize_lower(name),
                DepInfo {
                    category: category.to_owned(),
                    optional: value.get("optional").is_some_and(toml_bool),
                    package: package(value),
                    peer: false,
                    platform,
                    raw: name.clone(),
                    sha256: String::new(),
                    spec: value
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| value.get("version").and_then(toml_string))
                        .unwrap_or_else(|| "*".to_owned()),
                },
            );
        }
    }
}

#[inline]
pub fn parse_rust_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml(text)?;
    let mut deps = BTreeMap::new();
    put_tables(&mut deps, &data, false);
    let targets = data.get("target").and_then(Value::as_table);
    for table in targets.into_iter().flat_map(Map::values) {
        put_tables(&mut deps, table, true);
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
