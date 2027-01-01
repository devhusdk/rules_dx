use crate::aspects::splice;
use crate::manifests::{pretty, str_at};
use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use serde_json::{Map, Value};

pub(super) const LOCK_FILES_BEGIN: &str = "  # BEGIN GENERATED LOCK FILES\n";

pub(super) const LOCK_FILES_END: &str = "  # END GENERATED LOCK FILES\n";

pub(super) fn typos_config_toml(lock_files: &Value, current: &str) -> Result<String, String> {
    let mut names = String::new();
    for name in lock_files.as_array().ok_or("lock files: not a list")? {
        writeln!(names, "  {name},").map_err(|error| error.to_string())?;
    }
    splice(current, LOCK_FILES_BEGIN, LOCK_FILES_END, &names)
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
            "test_layout",
            "allow_warnings",
            "warnings",
        ] {
            if !manifest[key].is_null() {
                let _previous_2 = row.insert(key.to_owned(), manifest[key].clone());
            }
        }
        if row.len() > 1 {
            if row.contains_key("test_layout") {
                let _previous_4 = row.insert("title".to_owned(), manifest["title"].clone());
            }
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
