use alloc::collections::BTreeMap;
use core::iter;
use dx_lockfiles::dub::{self, Selection};
use dx_sdlang::Tag;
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
        add_tags(&mut deps, &tags);
        return Ok(deps);
    }
    let data: Value = serde_json::from_str(text).map_err(DepcheckError::ManifestJson)?;
    let configurations = data
        .get("configurations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for (name, value) in iter::once(&data)
        .chain(configurations)
        .filter_map(|block| block.get("dependencies")?.as_object())
        .flatten()
    {
        let version = value.as_str().or_else(|| value.get("version")?.as_str());
        let optional = value.get("optional").and_then(Value::as_bool) == Some(true);
        add_dep(&mut deps, name, version, optional);
    }
    Ok(deps)
}

fn add_tags(deps: &mut BTreeMap<String, DepInfo>, tags: &[Tag]) {
    for tag in tags {
        match (tag.name.as_str(), tag.values.first()) {
            ("configuration", _) => add_tags(deps, &tag.children),
            ("dependency", Some(name)) => {
                let attribute = |key| tag.attributes.get(key).map(String::as_str);
                let optional = matches!(attribute("optional"), Some("true" | "on"));
                add_dep(deps, name, attribute("version"), optional);
            }
            _ => {}
        }
    }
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
