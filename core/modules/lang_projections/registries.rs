use crate::manifests::{Manifests, core_families, json_decode_rows, pretty, str_at};
use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use serde_json::{Map, Value};

pub(super) const REFRESH: &str = "Generated from every <lang>/lang.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.";

const STARLARK_KEYS: [&str; 8] = [
    "limits",
    "platforms",
    "quality",
    "setup",
    "title",
    "toolchains",
    "unmanaged_lockfiles",
    "unsupported",
];

fn by_manifest_name(manifests: &BTreeMap<String, Value>) -> Result<Map<String, Value>, String> {
    let mut found = Map::new();
    for manifest in manifests.values() {
        let mut entry = manifest.clone();
        let object = entry.as_object_mut().ok_or("lang.json is not an object")?;
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .ok_or("lang.json has no name")?
            .to_owned();
        object.retain(|key, _| STARLARK_KEYS.contains(&key.as_str()));
        if found.insert(name.clone(), entry).is_some() {
            return Err(format!("lang.json name {name} is used twice"));
        }
    }
    Ok(found)
}

pub(super) fn langs_bzl(manifests: &Manifests, core: &Value) -> Result<String, String> {
    let langs_line = json_decode_rows("LANGS", &by_manifest_name(&manifests.languages)?)?;
    let core_line = json_decode_rows("CORE_FAMILIES", &core_families(core)?)?;
    let others_line = json_decode_rows(
        "NON_LANGUAGES",
        &by_manifest_name(&manifests.non_languages)?,
    )?;
    Ok(format!(
        "\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//ansible/...\", \"//config/tests\", \"//core/...\", \"//haskell/...\", \"//julia/...\", \"//ocaml/...\", \"//ruby/...\", \"//tools/...\"])\n\n{langs_line}\n{core_line}\n{others_line}"
    ))
}

pub(super) fn lock_registry_entries(
    manifests: &BTreeMap<String, Value>,
) -> Result<Vec<Value>, String> {
    let mut entries = BTreeMap::new();
    for manifest in manifests.values() {
        let hubs = manifest
            .get("setup")
            .and_then(|setup| setup.get("hubs"))
            .and_then(Value::as_array);
        for hub in hubs.into_iter().flatten() {
            if hub["lock"].is_null() {
                continue;
            }
            let ecosystem = str_at(&hub["ecosystem"], "setup.hubs ecosystem")?.to_owned();
            let previous = entries.insert(
                ecosystem.clone(),
                serde_json::json!({
                    "ecosystem": ecosystem,
                    "manifest": hub["manifest"],
                    "lock": hub["lock"],
                    "hub": hub["hub"],
                    "imports": hub["imports"],
                    "state": hub["state"],
                    "sources": hub.get("sources").cloned().unwrap_or_else(|| serde_json::json!([])),
                    "toolchain_inputs": hub.get("toolchain_inputs").cloned().unwrap_or_else(|| serde_json::json!([])),
                }),
            );
            if previous.is_some() {
                return Err(format!("setup.hubs ecosystem {ecosystem} has two locks"));
            }
        }
    }
    Ok(entries.into_values().collect())
}

pub(super) fn lock_registry_bzl(entries: &[Value]) -> Result<String, String> {
    let mut text = format!(
        "\"\"\"{REFRESH}\"\"\"\n\nvisibility([\"//core/...\", \"//deploy/...\", \"//elixir/...\", \"//julia/...\", \"//python/...\", \"//tools/...\"])\n\nLOCK_REGISTRY = {{\n"
    );
    for entry in entries {
        writeln!(text, "    {}: {{", entry["ecosystem"]).map_err(|error| error.to_string())?;
        for key in [
            "hub",
            "imports",
            "lock",
            "manifest",
            "sources",
            "state",
            "toolchain_inputs",
        ] {
            let value = match &entry[key] {
                Value::Null => continue,
                Value::Array(items) if items.is_empty() => continue,
                Value::Array(items) => format!(
                    "[{}]",
                    items
                        .iter()
                        .map(Value::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                other => other.to_string(),
            };
            writeln!(text, "        \"{key}\": {value},").map_err(|error| error.to_string())?;
        }
        text.push_str("    },\n");
    }
    text.push_str("}\n");
    Ok(text)
}

pub(super) fn lock_registry_json(entries: &[Value]) -> Result<String, String> {
    let mut rows = entries.to_vec();
    for entry in &mut rows {
        if let Some(object) = entry.as_object_mut() {
            let _previous = object.remove("state");
            let _sources = object.remove("sources");
            let _toolchain = object.remove("toolchain_inputs");
        }
    }
    pretty(&Value::Array(rows))
}

fn by_name(mut rows: Vec<(String, Value)>) -> Vec<Value> {
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    rows.into_iter().map(|(_, row)| row).collect()
}

fn languages_table(rows: Vec<(String, Value)>) -> Result<String, String> {
    pretty(&serde_json::json!({ "languages": by_name(rows) }))
}

pub(super) fn ecosystems_languages_json(
    manifests: &BTreeMap<String, Value>,
) -> Result<String, String> {
    let mut rows = Vec::new();
    for manifest in manifests.values() {
        if manifest["depcheck"].is_null() {
            continue;
        }
        let mut row = Map::new();
        for key in ["name", "depcheck", "semver", "ecosystems"] {
            let _previous = row.insert(key.to_owned(), manifest[key].clone());
        }
        if let Some(unmanaged) = manifest.get("unmanaged_lockfiles") {
            let _previous = row.insert("unmanaged_lockfiles".to_owned(), unmanaged.clone());
        }
        rows.push((
            str_at(&manifest["name"], "name")?.to_owned(),
            Value::Object(row),
        ));
    }
    languages_table(rows)
}

pub(super) fn core_manifests(core: &Value) -> Result<Vec<Value>, String> {
    let mut found = Vec::new();
    for key in ["quality", "docs"] {
        let rows = core[key]
            .as_array()
            .ok_or_else(|| format!("core_aspects {key} is not a list"))?;
        found.extend(rows.iter().map(|row| serde_json::json!({ key: row })));
    }
    Ok(found)
}

pub(super) fn families_languages_json(
    manifests: &BTreeMap<String, Value>,
    core: &Value,
) -> Result<String, String> {
    let mut rows = Vec::new();
    for manifest in manifests.values() {
        let mut row = Map::new();
        let _previous_1 = row.insert("name".to_owned(), manifest["name"].clone());
        for key in ["quality", "docs", "setup", "commands"] {
            if !manifest[key].is_null() {
                let _previous_2 = row.insert(key.to_owned(), manifest[key].clone());
            }
        }
        if row.len() > 1 {
            for key in ["ecosystems", "platforms", "manifests", "lockfiles", "pins"] {
                if !manifest[key].is_null() {
                    let _previous_3 = row.insert(key.to_owned(), manifest[key].clone());
                }
            }
            rows.push((
                str_at(&manifest["name"], "name")?.to_owned(),
                Value::Object(row),
            ));
        }
    }
    pretty(&serde_json::json!({ "core": core, "languages": by_name(rows) }))
}
