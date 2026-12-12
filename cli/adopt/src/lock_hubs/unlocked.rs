use super::RESOLVER_LOCKS;
use super::lookup::{lock_of, manifest_of};
use super::paths::root_match;
use crate::AdoptError;
use std::fs;
use std::path::Path;

pub(super) fn declares_dependency(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ]
    .iter()
    .any(|table| {
        json.get(table)
            .and_then(|deps| deps.as_object())
            .is_some_and(|deps| !deps.is_empty())
    })
}

fn pubspec_declares_dependency(path: &Path) -> bool {
    !dx_depcheck::parse_dart_manifest_packages(path).is_ok_and(|deps| deps.is_empty())
}

#[inline]
pub fn unlocked_manifests(root: &Path) -> Result<Vec<&'static str>, AdoptError> {
    let mut out = Vec::new();
    let cargo_lock = fs::metadata(root.join(lock_of("cargo")?));
    if root.join(manifest_of("cargo")?).is_file() && cargo_lock.map_or(true, |meta| meta.len() == 0)
    {
        out.push(manifest_of("cargo")?);
    }
    let pyproject = fs::read_to_string(root.join(manifest_of("uv")?))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok());
    if let Some(table) = pyproject {
        let tool = table.get("tool").and_then(|tool| tool.as_table());
        let other =
            tool.is_some_and(|tool| tool.contains_key("poetry") || tool.contains_key("pdm"));
        if table.contains_key("project") && !other && !root.join(lock_of("uv")?).exists() {
            out.push(manifest_of("uv")?);
        }
    }
    if wants_pnpm_lock(root)? {
        out.push(manifest_of("npm")?);
    }
    for ecosystem in RESOLVER_LOCKS {
        if let Some(manifest) = root_match(root, manifest_of(ecosystem)?)
            && root_match(root, lock_of(ecosystem)?).is_none()
            && (ecosystem != "pub" || pubspec_declares_dependency(&root.join(manifest)))
        {
            out.push(manifest_of(ecosystem)?);
        }
    }
    Ok(out)
}

fn wants_pnpm_lock(root: &Path) -> Result<bool, AdoptError> {
    let Ok(text) = fs::read_to_string(root.join(manifest_of("npm")?)) else {
        return Ok(false);
    };
    let declared = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|json| json.get("packageManager")?.as_str().map(str::to_owned))
        .is_some_and(|manager| manager.starts_with("pnpm@"));
    let other_lock = ["package-lock.json", "yarn.lock", lock_of("npm")?]
        .iter()
        .any(|lock| root.join(lock).exists());
    let workspace = root.join("pnpm-workspace.yaml").is_file();
    let depends = declares_dependency(&root.join(manifest_of("npm")?));
    Ok(((declared && depends) || workspace) && !other_lock)
}
