use super::MODULE_BAZEL;
use super::file_checks::{in_dir, optional_toml, parent_dirs, toml_table, uv_workspace_root};
use super::members::locked_members;
use super::types::{DependencySet, DependencySetsError, ResolvedSet};
use crate::lock_hubs::manifest_of;
use dx_depcheck::satisfies_py;
use dx_ecosystems::Ecosystem;
use dx_path_resolve::workspace;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::LazyLock;

const PYTHON_PINS: &str = include_str!("../../../../python/pins.json");

static PYTHON: LazyLock<Option<String>> = LazyLock::new(|| {
    let pins: serde_json::Value = serde_json::from_str(PYTHON_PINS).ok()?;
    let minor = pins.get("versions")?.get(0)?.as_str()?;
    let (_, pin) = pins
        .get("stripped")?
        .get(minor)?
        .as_object()?
        .iter()
        .next()?;
    let release = pin.get("archive")?.as_str()?.strip_prefix("cpython-")?;
    Some(release.split_once('+')?.0.to_owned())
});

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PythonLeftOut {
    pub manifest: String,
    pub python: &'static str,
    pub requires: String,
}

impl PythonLeftOut {
    #[must_use]
    #[inline]
    pub fn advice(&self) -> String {
        let Self {
            manifest,
            python,
            requires,
        } = self;
        format!(
            "{manifest} has requires-python = \"{requires}\", but rules_dx runs Python {python}; change requires-python to allow {python}"
        )
    }
}

#[must_use]
#[inline]
pub fn python_advice(workspace: &Path, manifests: &[String]) -> Option<String> {
    let name = Ecosystem::Uv.manifest_name();
    manifests
        .iter()
        .filter(|manifest| {
            Path::new(manifest)
                .file_name()
                .is_some_and(|file| file == name)
        })
        .find_map(|manifest| python_left_out(workspace, manifest).ok().flatten())
        .map(|left_out| left_out.advice())
}

#[inline]
pub fn python_left_out(
    workspace: &Path,
    manifest: &str,
) -> Result<Option<PythonLeftOut>, DependencySetsError> {
    let table = optional_toml(manifest, fs::read_to_string(workspace.join(manifest)))?;
    let requires = table.and_then(|root| {
        let range = root.get("project")?.get("requires-python")?.as_str()?;
        Some(range.to_owned())
    });
    Ok(requires
        .zip(PYTHON.as_deref())
        .filter(|(range, python)| satisfies_py(range, python) == Some(false))
        .map(|(range, python)| PythonLeftOut {
            manifest: manifest.to_owned(),
            python,
            requires: range,
        }))
}

#[inline]
pub fn locked_without_python(
    workspace: &Path,
    set: &DependencySet,
) -> Result<Vec<PythonLeftOut>, DependencySetsError> {
    let locked = set
        .locks
        .first()
        .is_some_and(|lock| fs::metadata(workspace.join(lock)).is_ok_and(|meta| meta.len() > 0));
    if set.ecosystem != Ecosystem::Uv || !locked {
        return Ok(Vec::new());
    }
    let mut manifests = set.manifests.clone();
    manifests.extend(locked_members(workspace, set)?);
    manifests.sort();
    manifests.dedup();
    manifests
        .iter()
        .filter_map(|manifest| python_left_out(workspace, manifest).transpose())
        .collect()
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
