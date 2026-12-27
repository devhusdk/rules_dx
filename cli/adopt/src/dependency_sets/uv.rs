use super::MODULE_BAZEL;
use super::file_checks::{in_dir, parent_dirs, toml_table, uv_workspace_root};
use super::types::{DependencySetsError, ResolvedSet};
use crate::lock_hubs::manifest_of;
use dx_path_resolve::workspace;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

const UV_PROJECT_KEYS: &[&str] = &[
    "conflicts",
    "constraint-dependencies",
    "default-groups",
    "dev-dependencies",
    "managed",
    "override-dependencies",
    "package",
    "sources",
    "workspace",
];

const UV_PACKAGE_FLAGS: &[(&str, &str)] = &[
    ("no-binary-package", "--no-binary-package"),
    ("no-build-package", "--no-build-package"),
];

pub(super) fn check_uv_settings(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    let mut dir = Some(set.dir.as_str());
    while let Some(current) = dir {
        let prefix = match current {
            "." => String::new(),
            _ => format!("{current}/"),
        };
        let config = format!("{prefix}uv.toml");
        if workspace.join(&config).is_file() {
            return Err(DependencySetsError::UnsupportedSettings {
                detail: format!("{config} exists"),
                name: set.name.clone(),
            });
        }
        if current != set.dir {
            let parent = format!("{prefix}{}", manifest_of("uv")?);
            if uv_workspace_root(workspace, &parent)? {
                return Err(DependencySetsError::UnsupportedSettings {
                    detail: format!("{parent} sets [tool.uv.workspace]"),
                    name: set.name.clone(),
                });
            }
        }
        dir = match current.rsplit_once('/') {
            Some((parent, _)) => Some(parent),
            None if current != "." => Some("."),
            None => None,
        };
    }
    for manifest in &set.manifests {
        let uv = tool_uv(workspace, set, manifest)?;
        let unsupported: Vec<&str> = uv
            .keys()
            .map(String::as_str)
            .filter(|key| {
                !UV_PROJECT_KEYS.contains(key)
                    && !UV_PACKAGE_FLAGS.iter().any(|&(applied, _)| applied == *key)
            })
            .collect();
        if !unsupported.is_empty() {
            return Err(DependencySetsError::UnsupportedSettings {
                detail: format!("{manifest} sets [tool.uv] {}", unsupported.join(", ")),
                name: set.name.clone(),
            });
        }
    }
    uv_package_flags(workspace, set).map(|_flags| ())
}

pub(crate) fn below_uv_workspace(workspace: &Path, dir: &str) -> Result<bool, DependencySetsError> {
    let manifest = manifest_of("uv")?;
    for parent in parent_dirs(dir).into_iter().skip(1) {
        if uv_workspace_root(workspace, &in_dir(parent, manifest))? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn tool_uv(
    workspace: &Path,
    set: &ResolvedSet,
    manifest: &str,
) -> Result<toml::Table, DependencySetsError> {
    let resolved = workspace::resolve_in_workspace(workspace, manifest).map_err(|error| {
        if error.kind() == ErrorKind::InvalidInput {
            DependencySetsError::OutsideWorkspace {
                name: set.name.clone(),
                path: manifest.to_owned(),
                rel: MODULE_BAZEL.to_owned(),
            }
        } else {
            DependencySetsError::Read {
                detail: error.to_string(),
                rel: manifest.to_owned(),
            }
        }
    })?;
    let bytes = fs::read(resolved).map_err(|error| DependencySetsError::Read {
        detail: error.to_string(),
        rel: manifest.to_owned(),
    })?;
    let text = String::from_utf8(bytes).map_err(|error| DependencySetsError::NotUtf8 {
        detail: error.to_string(),
        rel: manifest.to_owned(),
    })?;
    Ok(toml_table(manifest, &text)?
        .remove("tool")
        .and_then(|mut tool| tool.as_table_mut()?.remove("uv"))
        .and_then(|uv| match uv {
            toml::Value::Table(table) => Some(table),
            _ => None,
        })
        .unwrap_or_default())
}

#[inline]
pub fn uv_package_flags(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<Vec<String>, DependencySetsError> {
    let mut flags = Vec::new();
    for manifest in &set.manifests {
        let uv = tool_uv(workspace, set, manifest)?;
        for &(key, flag) in UV_PACKAGE_FLAGS {
            for package in package_names(set, manifest, key, uv.get(key))? {
                flags.push(format!("{flag}={package}"));
            }
        }
    }
    Ok(flags)
}

fn package_names(
    set: &ResolvedSet,
    manifest: &str,
    key: &str,
    value: Option<&toml::Value>,
) -> Result<Vec<String>, DependencySetsError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .and_then(|names| {
            names
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(|| DependencySetsError::UnsupportedSettings {
            detail: format!(
                "{manifest} sets [tool.uv] {key} to something other than package names"
            ),
            name: set.name.clone(),
        })
}
