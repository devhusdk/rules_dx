use super::lookup::{hub_of, lock_of, manifest_of, state_of};
use super::paths::root_match;
use super::{MODULE_FILE, RESOLVER_LOCKS};
use crate::AdoptError;
use crate::includes::included_modules;
use crate::module_pin::{parse_error, read_if_exists, read_listed};
use dx_error::line_at;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub(super) fn package_json(rel: &str, text: &str) -> Result<Value, AdoptError> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| parse_error(rel, Some(error.line()))(error))
}

pub(super) fn declares_dependency(root: &Path, rel: &str) -> Result<bool, AdoptError> {
    read_listed(root, rel)?.map_or(Ok(false), |text| {
        package_json(rel, &text).map(|json| lists_dependency(&json))
    })
}

fn lists_dependency(json: &Value) -> bool {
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
    if wants_uv_lock(root)? {
        out.push(manifest_of("uv")?);
    }
    if wants_pnpm_lock(root)? {
        out.push(manifest_of("npm")?);
    }
    for ecosystem in RESOLVER_LOCKS {
        let needs_lock = match root_match(root, manifest_of(ecosystem)?) {
            Ok(Some(manifest)) => match ecosystem {
                "hex" => wants_hex_lock(root)?,
                "pub" => pubspec_declares_dependency(&root.join(manifest)),
                _ => true,
            },
            Ok(None) => false,
            Err(_) => true,
        };
        if needs_lock && matches!(root_match(root, lock_of(ecosystem)?), Ok(None)) {
            out.push(manifest_of(ecosystem)?);
        }
    }
    Ok(out)
}

fn wants_hex_lock(root: &Path) -> Result<bool, AdoptError> {
    if matches!(root_match(root, state_of("hex")?), Ok(None))
        || unsupported_mix_lock(root)?.is_some()
    {
        return Ok(false);
    }
    let Some(text) = read_if_exists(root, MODULE_FILE)? else {
        return Ok(true);
    };
    let hex = hub_of("hex")?;
    Ok(included_modules(root, &text)?
        .iter()
        .all(|file| file.hub_bindings(&hex.extension, &hex.ecosystem).is_empty()))
}

pub(super) fn unsupported_mix_lock(root: &Path) -> Result<Option<String>, AdoptError> {
    let state = state_of("hex")?;
    Ok(fs::read_to_string(root.join(state))
        .ok()
        .and_then(|text| elixir_lock::unsupported_mix_entry(&text))
        .map(|reason| format!("{state}: {reason}")))
}

fn wants_uv_lock(root: &Path) -> Result<bool, AdoptError> {
    if root.join(lock_of("uv")?).exists() {
        return Ok(false);
    }
    let manifest = manifest_of("uv")?;
    let Some(text) = read_if_exists(root, manifest)? else {
        return Ok(false);
    };
    let table = text.parse::<toml::Table>().map_err(|error| {
        let line = error.span().map(|span| line_at(&text, span.start));
        parse_error(manifest, line)(error)
    })?;
    let other = table
        .get("tool")
        .and_then(|tool| tool.as_table())
        .is_some_and(|tool| tool.contains_key("poetry") || tool.contains_key("pdm"));
    Ok(table.contains_key("project") && !other)
}

fn wants_pnpm_lock(root: &Path) -> Result<bool, AdoptError> {
    let locked = ["package-lock.json", "yarn.lock", lock_of("npm")?]
        .iter()
        .any(|lock| root.join(lock).exists());
    if locked {
        return Ok(false);
    }
    let manifest = manifest_of("npm")?;
    let Some(text) = read_listed(root, manifest)? else {
        return Ok(false);
    };
    if root.join("pnpm-workspace.yaml").is_file() {
        return Ok(true);
    }
    if !text.contains("pnpm@") {
        return Ok(false);
    }
    let json = package_json(manifest, &text)?;
    let declared = json
        .get("packageManager")
        .and_then(Value::as_str)
        .is_some_and(|manager| manager.starts_with("pnpm@"));
    Ok(declared && lists_dependency(&json))
}
