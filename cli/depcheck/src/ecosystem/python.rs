use alloc::collections::BTreeMap;
use core::str::FromStr as _;
use dx_lockfiles::uv::{self, Package};
use std::path::Path;

use pep440_rs::{Version, VersionSpecifiers};
use toml::Value;
use toml::map::Map;

use crate::toml_util::parse_toml_file;
use crate::{DepInfo, DepcheckError};

use super::{push_version, put};

const PLATFORM_MARKERS: [&str; 4] = ["sys_platform", "sys-platform", "platform_system", "os_name"];

struct Requirement {
    name: String,
    platform: bool,
    spec: String,
}

#[inline]
#[must_use]
pub fn normalize_py(name: &str) -> String {
    dx_ecosystems::pep503_name(name).replace('-', "_")
}

fn parse_requirement(item: &str) -> Option<Requirement> {
    let (head, marker) = item.split_once(';').map_or_else(
        || (item.trim(), None),
        |(left, right)| (left.trim(), Some(right)),
    );
    let end = head
        .char_indices()
        .find(|entry| !(entry.1.is_ascii_alphanumeric() || matches!(entry.1, '-' | '_' | '.')))
        .map_or(head.len(), |entry| entry.0);
    if end == 0 {
        return None;
    }
    let (name, tail) = head.split_at_checked(end)?;
    let after_extras = tail.trim_start().strip_prefix('[').map_or_else(
        || tail.trim(),
        |inner| inner.split_once(']').map_or("", |(_, after)| after),
    );
    let spec = VersionSpecifiers::from_str(after_extras.trim()).map_or_else(
        |_| "*".to_owned(),
        |specifiers| {
            let text = specifiers.to_string();
            if text.is_empty() {
                "*".to_owned()
            } else {
                text
            }
        },
    );
    let platform = marker.is_some_and(|condition| {
        PLATFORM_MARKERS
            .iter()
            .any(|marker_name| condition.contains(marker_name))
    });
    Some(Requirement {
        name: name.to_owned(),
        platform,
        spec,
    })
}

#[inline]
#[must_use]
pub fn satisfies_py(spec: &str, locked: &str) -> Option<bool> {
    let specifiers = VersionSpecifiers::from_str(spec.trim()).ok()?;
    let version = Version::from_str(locked.trim()).ok()?;
    Some(specifiers.contains(&version))
}

fn put_list(deps: &mut BTreeMap<String, DepInfo>, list: &Value, category: &str, optional: bool) {
    for requirement in list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(parse_requirement)
    {
        put(
            deps,
            normalize_py(&requirement.name),
            DepInfo {
                category: category.to_owned(),
                optional,
                package: String::new(),
                peer: false,
                platform: requirement.platform,
                raw: requirement.name,
                sha256: String::new(),
                spec: requirement.spec,
            },
        );
    }
}

#[inline]
pub fn parse_python_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let project = data.get("project");
    let mut deps = BTreeMap::new();
    if let Some(list) = project.and_then(|table| table.get("dependencies")) {
        put_list(&mut deps, list, "prod", false);
    }
    let extras = project.and_then(|table| table.get("optional-dependencies"));
    for (lists, optional) in [(extras, true), (data.get("dependency-groups"), false)] {
        for list in lists
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(Map::values)
        {
            put_list(&mut deps, list, "dev", optional);
        }
    }
    Ok(deps)
}

pub(crate) fn locked_packages(path: &Path) -> Result<Vec<Package>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(uv::lock(&text).map_err(DepcheckError::LockFile)?.packages)
}

#[inline]
pub fn parse_python_lock(path: &Path) -> Result<crate::LockVersions, DepcheckError> {
    let mut pkgs = crate::LockVersions::new();
    for package in locked_packages(path)? {
        push_version(
            &mut pkgs,
            normalize_py(&package.name),
            package.version.unwrap_or_default(),
        );
    }
    Ok(pkgs)
}
