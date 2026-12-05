//! Dependency parsing for the jvm ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::path::Path;
use toml::Value as TomlValue;

use dx_ecosystems::Ecosystem;

use crate::toml_util::{toml_bool, toml_string};
use crate::{DepInfo, DepcheckError};

use super::normalize_lower;

/// Parses the jvm manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_jvm_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let data: TomlValue = toml::from_str(&text).map_err(DepcheckError::ManifestToml)?;
    let mut deps = BTreeMap::new();
    let items = data
        .get("dep")
        .and_then(|found| found.as_array())
        .cloned()
        .unwrap_or_default();
    for item in items {
        let grp = item
            .get("group")
            .and_then(toml_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let art = item
            .get("artifact")
            .and_then(toml_string)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let ver = item
            .get("version")
            .and_then(toml_string)
            .unwrap_or_else(|| "*".to_owned())
            .trim()
            .to_owned();
        if grp.is_empty() || art.is_empty() {
            return Err(DepcheckError::JvmEntry);
        }
        let scope = item
            .get("scope")
            .and_then(toml_string)
            .unwrap_or_else(|| "compile".to_owned())
            .trim()
            .to_lowercase();
        let category = if scope == "test" || scope == "dev" {
            "dev"
        } else {
            "prod"
        };
        let key = normalize_lower(&format!("{grp}:{art}"));
        let _previous = deps.insert(
            key,
            DepInfo {
                category: category.to_owned(),
                optional: item.get("optional").is_some_and(toml_bool),
                package: String::new(),
                peer: false,
                platform: item.get("platform").is_some_and(toml_bool),
                raw: format!("{grp}:{art}"),
                sha256: String::new(),
                spec: ver,
            },
        );
    }
    Ok(deps)
}

/// Parses the jvm lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_jvm_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    let mut pkgs = BTreeMap::new();
    if let Some(arts) = data.get("artifacts").and_then(|found| found.as_object()) {
        for (coord, info) in arts {
            let ver = info
                .get("version")
                .and_then(|found| found.as_str())
                .unwrap_or("")
                .to_owned();
            let _previous = pkgs.insert(normalize_lower(coord), ver);
        }
    }
    Ok(pkgs)
}

fn maven_lock_label() -> String {
    let lock = Ecosystem::Maven
        .registry_names()
        .into_iter()
        .find(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .unwrap_or_default();
    format!("\"//third_party/jvm:{lock}\"")
}

fn maven_install_artifacts(text: &str) -> Option<&str> {
    let label = maven_lock_label();
    let mut rest = text;
    while let Some((_, body)) = rest.split_once("maven.install(") {
        let mut depth = 1usize;
        let mut end = body.len();
        for (at, ch) in body.char_indices() {
            match ch {
                '(' => depth = depth.saturating_add(1),
                ')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = at;
                        break;
                    }
                }
                _ => {}
            }
        }
        let (call, tail) = body.split_at_checked(end).unwrap_or((body, ""));
        if call.contains(&label) {
            let list = call.get(call.find("artifacts")?..)?;
            let open = list.find('[')?;
            let close = open.saturating_add(list.get(open..)?.find(']')?);
            return list.get(open..close);
        }
        rest = tail;
    }
    None
}

fn catalog_coords(text: &str) -> Result<Vec<String>, DepcheckError> {
    let data: TomlValue = toml::from_str(text).map_err(DepcheckError::ManifestToml)?;
    let versions = data.get("versions").and_then(TomlValue::as_table);
    let Some(libraries) = data.get("libraries").and_then(TomlValue::as_table) else {
        return Ok(Vec::new());
    };
    let mut coords = Vec::new();
    for entry in libraries.values() {
        if let Some(coord) = entry.as_str() {
            coords.push(coord.to_owned());
            continue;
        }
        let module = entry.get("module").and_then(TomlValue::as_str).map_or_else(
            || {
                let group = entry.get("group").and_then(TomlValue::as_str)?;
                let name = entry.get("name").and_then(TomlValue::as_str)?;
                Some(format!("{group}:{name}"))
            },
            |module| Some(module.to_owned()),
        );
        let version = entry.get("version").and_then(|value| {
            value.as_str().map(str::to_owned).or_else(|| {
                let name = value.get("ref")?.as_str()?;
                versions?.get(name)?.as_str().map(str::to_owned)
            })
        });
        if let (Some(artifact), Some(release)) = (module, version) {
            coords.push(format!("{artifact}:{release}"));
        }
    }
    Ok(coords)
}

/// Parses a maven artifacts list or version catalog at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_maven_artifacts_list(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let coords = if path.extension().is_some_and(|ext| ext == "toml") {
        catalog_coords(&text)?
    } else {
        let list = maven_install_artifacts(&text).ok_or(DepcheckError::NoMavenCoords)?;
        let re = Regex::new(r#""([^":\s]+:[^":\s]+:[^":\s]+)""#)
            .map_err(DepcheckError::ManifestRegex)?;
        re.captures_iter(list)
            .map(|caps| caps[1].to_owned())
            .collect()
    };
    let mut deps = BTreeMap::new();
    for coord in coords {
        let mut parts = coord.split(':');
        let (Some(group), Some(artifact), Some(version)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if parts.next().is_some() {
            continue;
        }
        let _previous = deps.insert(
            normalize_lower(&format!("{group}:{artifact}")),
            DepInfo {
                category: "prod".to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: format!("{group}:{artifact}"),
                sha256: String::new(),
                spec: version.to_owned(),
            },
        );
    }
    if deps.is_empty() {
        return Err(DepcheckError::NoMavenCoords);
    }
    Ok(deps)
}
