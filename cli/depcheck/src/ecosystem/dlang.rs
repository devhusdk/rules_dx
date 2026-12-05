//! Dependency parsing for the dlang ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

/// Parses the d manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_d_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    if path.extension().is_some_and(|ext| ext == "sdl") {
        let line_re =
            Regex::new(r#"^dependency\s+"([^"]+)"(.*)$"#).map_err(DepcheckError::ManifestRegex)?;
        let version_re =
            Regex::new(r#"\bversion\s*=\s*"([^"]*)""#).map_err(DepcheckError::ManifestRegex)?;
        let optional_re =
            Regex::new(r"\boptional\s*=\s*true\b").map_err(DepcheckError::ManifestRegex)?;
        for line in text.lines() {
            let Some(caps) = line_re.captures(line.trim()) else {
                continue;
            };
            let version = version_re
                .captures(&caps[2])
                .map(|found| found[1].to_owned());
            add_dep(
                &mut deps,
                &caps[1],
                version.as_deref(),
                optional_re.is_match(&caps[2]),
            );
        }
        return Ok(deps);
    }
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::ManifestJson)?;
    for (name, value) in data
        .get("dependencies")
        .and_then(|found| found.as_object())
        .into_iter()
        .flatten()
    {
        let version = value.as_str().or_else(|| value.get("version")?.as_str());
        let optional = value.get("optional").and_then(Value::as_bool) == Some(true);
        add_dep(&mut deps, name, version, optional);
    }
    Ok(deps)
}

fn add_dep(
    deps: &mut BTreeMap<String, DepInfo>,
    name: &str,
    version: Option<&str>,
    optional: bool,
) {
    let base = name.split(':').next().unwrap_or(name);
    put(
        deps,
        normalize_lower(base),
        DepInfo {
            category: "prod".to_owned(),
            optional,
            package: String::new(),
            peer: false,
            platform: false,
            raw: base.to_owned(),
            sha256: String::new(),
            spec: d_spec(version.unwrap_or("")),
        },
    );
}

fn d_spec(raw: &str) -> String {
    let version = raw.trim();
    if version.is_empty() || version.starts_with('~') && !version.starts_with("~>") {
        return "*".to_owned();
    }
    let mut spec = String::new();
    for part in version.split_whitespace() {
        if !spec.is_empty() {
            spec.push(',');
        }
        spec.push_str(part);
    }
    spec
}

/// Parses the d lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_d_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    let mut pkgs = BTreeMap::new();
    for (name, value) in data
        .get("versions")
        .and_then(|found| found.as_object())
        .into_iter()
        .flatten()
    {
        let version = value.as_str().unwrap_or("*");
        let _previous = pkgs.insert(normalize_lower(name), version.to_owned());
    }
    Ok(pkgs)
}
