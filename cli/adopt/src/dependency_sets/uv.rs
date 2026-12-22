use super::MODULE_BAZEL;
use super::file_checks::uv_workspace_root;
use super::types::{DependencySetsError, ResolvedSet};
use crate::lock_hubs::manifest_of;
use dx_error::line_at;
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
            if uv_workspace_root(&workspace.join(&parent)) {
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
        let resolved = workspace::resolve_in_workspace(workspace, manifest).map_err(|error| {
            if error.kind() == ErrorKind::InvalidInput {
                DependencySetsError::OutsideWorkspace {
                    name: set.name.clone(),
                    path: manifest.clone(),
                    rel: MODULE_BAZEL.to_owned(),
                }
            } else {
                DependencySetsError::Read {
                    detail: error.to_string(),
                    rel: manifest.clone(),
                }
            }
        })?;
        let bytes = fs::read(resolved).map_err(|error| DependencySetsError::Read {
            detail: error.to_string(),
            rel: manifest.clone(),
        })?;
        let text = String::from_utf8(bytes).map_err(|error| DependencySetsError::NotUtf8 {
            detail: error.to_string(),
            rel: manifest.clone(),
        })?;
        let table: toml::Table =
            toml::from_str(&text).map_err(|error| DependencySetsError::InvalidToml {
                detail: error.to_string(),
                line: error.span().map(|span| line_at(&text, span.start)),
                rel: manifest.clone(),
            })?;
        let unsupported: Vec<&str> = table
            .get("tool")
            .and_then(|tool| tool.get("uv"))
            .and_then(toml::Value::as_table)
            .map(|uv| {
                uv.keys()
                    .map(String::as_str)
                    .filter(|key| !UV_PROJECT_KEYS.contains(key))
                    .collect()
            })
            .unwrap_or_default();
        if !unsupported.is_empty() {
            return Err(DependencySetsError::UnsupportedSettings {
                detail: format!("{manifest} sets [tool.uv] {}", unsupported.join(", ")),
                name: set.name.clone(),
            });
        }
    }
    Ok(())
}
