use crate::aspects::splice;
use crate::manifests::{pretty, str_at};
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use serde_json::{Map, Value};

pub(super) const REFRESH: &str = "Generated from every <lang>/lang.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`.";

pub(super) const LOCK_FILES_BEGIN: &str = "  # BEGIN GENERATED LOCK FILES\n";

pub(super) const LOCK_FILES_END: &str = "  # END GENERATED LOCK FILES\n";

pub(super) fn lock_files(manifests: &BTreeMap<String, Value>) -> Result<BTreeSet<&str>, String> {
    let mut found = BTreeSet::new();
    for manifest in manifests.values() {
        let hubs = manifest
            .get("setup")
            .and_then(|setup| setup.get("hubs"))
            .and_then(Value::as_array);
        for lock in hubs
            .into_iter()
            .flatten()
            .flat_map(|hub| [&hub["lock"], &hub["state"]])
            .filter(|lock| !lock.is_null())
        {
            let _new = found.insert(str_at(lock, "setup.hubs lock")?);
        }
        for lock in manifest["lockfiles"].as_array().into_iter().flatten() {
            let _new = found.insert(str_at(lock, "lockfiles")?);
        }
        let unmanaged = manifest["unmanaged_lockfiles"].as_object();
        found.extend(
            unmanaged
                .into_iter()
                .flat_map(Map::keys)
                .map(String::as_str),
        );
    }
    Ok(found)
}

pub(super) fn lock_files_json(manifests: &BTreeMap<String, Value>) -> Result<String, String> {
    pretty(&serde_json::json!(lock_files(manifests)?))
}

pub(super) fn typos_config_toml(
    manifests: &BTreeMap<String, Value>,
    current: &str,
) -> Result<String, String> {
    let mut names = String::new();
    for name in lock_files(manifests)? {
        writeln!(names, "  {},", Value::from(name)).map_err(|error| error.to_string())?;
    }
    splice(current, LOCK_FILES_BEGIN, LOCK_FILES_END, &names)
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
                    "extension": hub["extension"],
                    "tag": hub["tag"],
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
        if manifest["semver"].is_null() {
            continue;
        }
        let mut row = Map::new();
        for key in ["name", "semver", "ecosystems"] {
            let _previous = row.insert(key.to_owned(), manifest[key].clone());
        }
        for key in ["depcheck", "unmanaged_lockfiles", "unmanaged_manifests"] {
            if let Some(value) = manifest.get(key) {
                let _previous = row.insert(key.to_owned(), value.clone());
            }
        }
        if let Some(locks) = manifest["lockfiles"]
            .as_array()
            .filter(|locks| !locks.is_empty())
        {
            let _previous = row.insert("lockfiles".to_owned(), locks.clone().into());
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
        for key in [
            "rule_files",
            "shared_rule_files",
            "quality",
            "docs",
            "setup",
            "commands",
        ] {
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
