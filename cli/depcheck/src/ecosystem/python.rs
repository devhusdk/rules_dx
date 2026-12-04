//! Dependency parsing for the python ecosystem.

use alloc::collections::BTreeMap;
use core::str::FromStr as _;
use regex::Regex;
use std::fs;
use std::path::Path;

use pep440_rs::{Version, VersionSpecifiers};

use crate::toml_util::{parse_toml_file, toml_string};
use crate::{DepInfo, DepcheckError};

use super::{push_version, put};

const PLATFORM_MARKERS: [&str; 4] = ["sys_platform", "sys-platform", "platform_system", "os_name"];

struct Requirement {
    name: String,
    platform: bool,
    spec: String,
}

/// Normalises a Python package name the way PEP 503 does, with underscores.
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
        spec,
        platform,
    })
}

/// Whether `locked` satisfies the PEP 440 specifier `spec`; `None` when either does not parse.
#[inline]
#[must_use]
pub fn satisfies_py(spec: &str, locked: &str) -> Option<bool> {
    let specifiers = VersionSpecifiers::from_str(spec.trim()).ok()?;
    let version = Version::from_str(locked.trim()).ok()?;
    Some(specifiers.contains(&version))
}

/// Parses the python manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_python_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps: BTreeMap<String, DepInfo> = BTreeMap::new();
    if let Some(proj) = data.get("project").and_then(|found| found.as_table()) {
        if let Some(list) = proj.get("dependencies").and_then(|found| found.as_array()) {
            for item in list {
                let Some(text) = item.as_str() else { continue };
                let Some(requirement) = parse_requirement(text) else {
                    continue;
                };
                put(
                    &mut deps,
                    normalize_py(&requirement.name),
                    DepInfo {
                        spec: requirement.spec,
                        category: "prod".to_owned(),
                        optional: false,
                        platform: requirement.platform,
                        raw: requirement.name,
                        peer: false,
                        sha256: String::new(),
                        package: String::new(),
                    },
                );
            }
        }
        if let Some(opt) = proj
            .get("optional-dependencies")
            .and_then(|found| found.as_table())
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
                            spec: requirement.spec,
                            category: "dev".to_owned(),
                            optional: true,
                            platform: false,
                            raw: requirement.name,
                            peer: false,
                            sha256: String::new(),
                            package: String::new(),
                        },
                    );
                }
            }
        }
    }
    if let Some(groups) = data
        .get("dependency-groups")
        .and_then(|found| found.as_table())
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
                        spec: requirement.spec,
                        category: "dev".to_owned(),
                        optional: false,
                        platform: false,
                        raw: requirement.name,
                        peer: false,
                        sha256: String::new(),
                        package: String::new(),
                    },
                );
            }
        }
    }
    Ok(deps)
}

/// Parses the python lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_python_lock(path: &Path) -> Result<crate::LockVersions, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: toml::Value = toml::from_str(&text).map_err(DepcheckError::LockToml)?;
    let mut pkgs = crate::LockVersions::new();
    if let Some(list) = data.get("package").and_then(|found| found.as_array()) {
        for item in list {
            let name = item.get("name").and_then(toml_string).unwrap_or_default();
            let ver = item
                .get("version")
                .and_then(toml_string)
                .unwrap_or_default();
            if !name.is_empty() {
                push_version(&mut pkgs, normalize_py(&name), ver);
            }
        }
    }
    if pkgs.is_empty() {
        let re = Regex::new(r#"name\s*=\s*"([^"]+)"\s*\n\s*version\s*=\s*"([^"]+)""#)
            .map_err(DepcheckError::LockRegex)?;
        for caps in re.captures_iter(&text) {
            push_version(&mut pkgs, normalize_py(&caps[1]), caps[2].to_owned());
        }
    }
    Ok(pkgs)
}
