use alloc::collections::BTreeMap;
use dx_lockfiles::dub::{self, Selection};
use serde_json::Value;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

#[inline]
pub fn parse_d_manifest(
    path: &Path,
    text: &str,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    if path.extension().is_some_and(|ext| ext == "sdl") {
        let tags = dx_sdlang::parse(text)
            .map_err(|error| DepcheckError::ManifestParse(error.to_string()))?;
        for tag in tags.iter().filter(|tag| tag.name == "dependency") {
            let Some(name) = tag.values.first() else {
                continue;
            };
            let attribute = |key| tag.attributes.get(key).map(String::as_str);
            let optional = matches!(attribute("optional"), Some("true" | "on"));
            add_dep(&mut deps, name, attribute("version"), optional);
        }
        return Ok(deps);
    }
    let data: Value = serde_json::from_str(text).map_err(DepcheckError::ManifestJson)?;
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

#[inline]
pub fn parse_d_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let selections = dub::selections(&text).map_err(DepcheckError::LockFile)?;
    Ok(selections
        .into_iter()
        .map(|(name, selection)| {
            let version = match selection {
                Selection::Path(_) | Selection::Repository { .. } => "*".to_owned(),
                Selection::Version(version) => version,
            };
            (normalize_lower(&name), version)
        })
        .collect())
}
