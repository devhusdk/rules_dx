use alloc::collections::BTreeMap;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub(super) fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

pub(super) fn read_manifest(path: &Path) -> Result<Value, String> {
    let text = read_text(path)?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn read_languages(path: &Path) -> Result<BTreeMap<String, Value>, String> {
    let text = read_text(path)?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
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

pub(super) fn json_decode_line(name: &str, value: &Value) -> Result<String, String> {
    let body = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    if body.contains('\\') || body.contains("\"\"\"") {
        return Err(format!("{name} cannot embed escapes or triple quotes"));
    }
    Ok(format!("{name} = json.decode(\"\"\"{body}\"\"\")\n"))
}
