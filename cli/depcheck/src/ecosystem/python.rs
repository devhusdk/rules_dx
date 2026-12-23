use alloc::collections::BTreeMap;
use core::str::FromStr as _;
use dx_lockfiles::uv::{self, Package};
use std::path::Path;

use pep440_rs::{Version, VersionSpecifiers};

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

#[inline]
pub fn parse_python_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps: BTreeMap<String, DepInfo> = BTreeMap::new();
    if let Some(proj) = data.get("project").and_then(toml::Value::as_table) {
        if let Some(list) = proj.get("dependencies").and_then(toml::Value::as_array) {
            for item in list {
                let Some(text) = item.as_str() else { continue };
                let Some(requirement) = parse_requirement(text) else {
                    continue;
                };
                put(
                    &mut deps,
                    normalize_py(&requirement.name),
                    DepInfo {
                        category: "prod".to_owned(),
                        optional: false,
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
        if let Some(opt) = proj
            .get("optional-dependencies")
            .and_then(toml::Value::as_table)
        {
            for items in opt.values() {
                let Some(list) = items.as_array() else {
                    continue;
                };
                for item in list {
                    let Some(text) = item.as_str() else { continue };
                    let Some(requirement) = parse_requirement(text) else {
                        continue;
                    };
                    put(
                        &mut deps,
                        normalize_py(&requirement.name),
                        DepInfo {
                            category: "dev".to_owned(),
                            optional: true,
                            package: String::new(),
                            peer: false,
                            platform: false,
                            raw: requirement.name,
                            sha256: String::new(),
                            spec: requirement.spec,
                        },
                    );
                }
            }
        }
    }
    if let Some(groups) = data
        .get("dependency-groups")
        .and_then(toml::Value::as_table)
    {
        for items in groups.values() {
            let Some(list) = items.as_array() else {
                continue;
            };
            for item in list {
                let Some(text) = item.as_str() else { continue };
                let Some(requirement) = parse_requirement(text) else {
                    continue;
                };
                put(
                    &mut deps,
                    normalize_py(&requirement.name),
                    DepInfo {
                        category: "dev".to_owned(),
                        optional: false,
                        package: String::new(),
                        peer: false,
                        platform: false,
                        raw: requirement.name,
                        sha256: String::new(),
                        spec: requirement.spec,
                    },
                );
            }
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
