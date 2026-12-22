use alloc::collections::BTreeMap;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const CORE_FAMILY_KEYS: [&str; 2] = ["classes", "defaults"];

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

pub(super) struct Manifests {
    pub(super) languages: BTreeMap<String, Value>,
    pub(super) non_languages: BTreeMap<String, Value>,
}

pub(super) fn manifests(paths: &[PathBuf]) -> Result<Manifests, String> {
    let mut languages = BTreeMap::new();
    let mut non_languages = BTreeMap::new();
    for path in paths {
        let dir = lang_dir(path)?;
        let found = if NON_LANGUAGE.contains(&dir) {
            &mut non_languages
        } else {
            &mut languages
        };
        let _previous = found.insert(dir.to_owned(), with_defaults(read_manifest(path)?)?);
    }
    Ok(Manifests {
        languages,
        non_languages,
    })
}

pub(super) fn with_defaults(mut manifest: Value) -> Result<Value, String> {
    let name = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let extensions = manifest.pointer("/quality/file_extensions").cloned();
    if let Some(docs) = manifest.get_mut("docs").and_then(Value::as_object_mut) {
        if let Some(marks) = extensions {
            let _extensions = docs.entry("file_extensions").or_insert(marks);
        }
        let _aspects = docs
            .entry("aspects")
            .or_insert_with(|| json!([format!("real_{name}_docs_aspect")]));
    }
    if let Some(quality) = manifest.get_mut("quality").and_then(Value::as_object_mut) {
        let family = quality
            .get("family")
            .and_then(Value::as_str)
            .unwrap_or(&name)
            .to_owned();
        let _classes = quality.entry("classes").or_insert_with(|| json!([family]));
        if let Some(Value::Array(capabilities)) = quality.remove("capabilities")
            && let Some(aspects) = quality
                .entry("aspects")
                .or_insert_with(|| json!({}))
                .as_object_mut()
        {
            for value in &capabilities {
                let capability = str_at(value, "quality.capabilities entry")?;
                let _aspects = aspects
                    .entry(capability)
                    .or_insert_with(|| json!([format!("real_{family}_{capability}_aspect")]));
            }
        }
    }
    Ok(manifest)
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
        if !entry.contains_key("classes") {
            return Err(format!("core_aspects family {family} needs classes"));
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
    json_decode(name, &body)
}

pub(super) fn json_decode_rows(name: &str, rows: &Map<String, Value>) -> Result<String, String> {
    let lines: Vec<String> = rows
        .iter()
        .map(|(key, row)| format!("\n  {}: {row}", Value::from(key.as_str())))
        .collect();
    json_decode(name, &format!("{{{}\n}}", lines.join(",")))
}

fn json_decode(name: &str, body: &str) -> Result<String, String> {
    if body.contains('\\') || body.contains("\"\"\"") {
        return Err("langs.bzl cannot embed escapes or triple quotes".to_owned());
    }
    Ok(format!("{name} = json.decode(\"\"\"{body}\"\"\")\n"))
}
