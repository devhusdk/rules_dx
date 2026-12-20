use alloc::collections::BTreeMap;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

const CORE_FAMILY_KEYS: [&str; 3] = ["owner", "classes", "defaults"];

const NON_LANGUAGE: [&str; 1] = ["appimage"];

pub(super) fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

pub(super) fn read_manifest(path: &Path) -> Result<Value, String> {
    let text = read_text(path)?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

fn lang_dir(path: &Path) -> Result<&str, String> {
    path.parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{}: no language directory", path.display()))
}

pub(super) fn manifests(paths: &[PathBuf]) -> Result<BTreeMap<String, Value>, String> {
    let mut found = BTreeMap::new();
    for path in paths {
        let dir = lang_dir(path)?;
        if NON_LANGUAGE.contains(&dir) {
            continue;
        }
        let _previous = found.insert(dir.to_owned(), read_manifest(path)?);
    }
    Ok(found)
}

pub(super) fn non_language_platforms(paths: &[PathBuf]) -> Result<Map<String, Value>, String> {
    let mut found = Map::new();
    for path in paths {
        let dir = lang_dir(path)?;
        if !NON_LANGUAGE.contains(&dir) {
            continue;
        }
        let platforms = read_manifest(path)?
            .get_mut("platforms")
            .map(Value::take)
            .filter(Value::is_array)
            .ok_or_else(|| format!("{}: platforms is not a list", path.display()))?;
        let _previous = found.insert(dir.to_owned(), platforms);
    }
    Ok(found)
}

pub(super) fn str_at<'text>(value: &'text Value, what: &str) -> Result<&'text str, String> {
    value
        .as_str()
        .ok_or_else(|| format!("{what} is not a string"))
}

pub(super) fn pretty(value: &Value) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    text.push('\n');
    Ok(text)
}

pub(super) fn core_families(core: &Value) -> Result<Map<String, Value>, String> {
    let rows = core["quality"]
        .as_array()
        .ok_or("core_aspects quality is not a list")?;
    let mut families = Map::new();
    for row in rows {
        let Some(family_value) = row.get("family") else {
            if row.get("aspects").is_none_or(Value::is_null) {
                return Err(format!(
                    "core_aspects row {} names no family or aspects",
                    row["bzl"]
                ));
            }
            let marked = ["file_extensions", "file_names"].iter().any(|key| {
                row.get(key)
                    .and_then(Value::as_array)
                    .is_some_and(|marks| !marks.is_empty())
            });
            if !marked {
                return Err(format!(
                    "core_aspects row {} names no family or file marks",
                    row["bzl"]
                ));
            }
            continue;
        };
        let family = str_at(family_value, "core_aspects family")?;
        let mut entry = Map::new();
        for key in CORE_FAMILY_KEYS {
            if let Some(value) = row.get(key) {
                let _previous = entry.insert(key.to_owned(), value.clone());
            }
        }
        if !entry.contains_key("owner") || !entry.contains_key("classes") {
            return Err(format!(
                "core_aspects family {family} needs an owner and classes"
            ));
        }
        if families
            .insert(family.to_owned(), Value::Object(entry))
            .is_some()
        {
            return Err(format!("core_aspects family {family} is listed twice"));
        }
    }
    Ok(families)
}

pub(super) fn json_decode_line(name: &str, value: &Value) -> Result<String, String> {
    let body = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    if body.contains('\\') || body.contains("\"\"\"") {
        return Err("langs.bzl cannot embed escapes or triple quotes".to_owned());
    }
    Ok(format!("{name} = json.decode(\"\"\"{body}\"\"\")\n"))
}
