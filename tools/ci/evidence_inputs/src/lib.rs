//! Validates the inputs of the evidence workflow.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use serde_json::{Value, json};

const TASKS: [&str; 4] = ["test", "build", "coverage", "build_scripts"];

const DISPLAYS: [&str; 4] = ["xcb", "wayland", "xcb,wayland", "wayland,xcb"];

/// Accepted workflow inputs.
#[derive(Debug)]
#[non_exhaustive]
pub struct Validated {
    /// Step outputs as name and value pairs.
    pub outputs: Vec<(String, String)>,
    /// One-line summary of the accepted inputs.
    pub summary: String,
}

fn name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || "_.+@=,/-".contains(ch)
}

fn is_pattern(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("//") else {
        return false;
    };
    let (path, target) = match rest.split_once(':') {
        Some((path, target)) => (path, Some(target)),
        None => (rest, None),
    };
    path.chars().all(name_char)
        && target
            .is_none_or(|name| name == "*" || (!name.is_empty() && name.chars().all(name_char)))
}

fn is_flag(text: &str) -> bool {
    if let Some(name) = text.strip_prefix("--config=") {
        return !name.is_empty() && name.chars().all(name_char);
    }
    match text
        .strip_prefix("--//")
        .and_then(|rest| rest.split_once('='))
    {
        Some((label, value)) => {
            !label.is_empty()
                && label.chars().all(|ch| name_char(ch) || ch == ':')
                && !value.is_empty()
                && value.chars().all(name_char)
        }
        None => false,
    }
}

const fn json_type(value: &Value) -> &'static str {
    match *value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn quoted(items: &[String]) -> String {
    let quoted_items: Vec<String> = items.iter().map(|item| format!("'{item}'")).collect();
    format!("[{}]", quoted_items.join(", "))
}

fn parse_platforms(text: &str) -> Result<Vec<String>, String> {
    let Ok(parsed) = serde_json::from_str::<Value>(text) else {
        return Err("platforms must be a JSON array".into());
    };
    let Some(list) = parsed.as_array() else {
        return Err(format!(
            "platforms must be a JSON array, got a JSON {}",
            json_type(&parsed)
        ));
    };
    if list.is_empty() {
        return Err("platforms must be a non-empty JSON array".into());
    }
    let mut platforms = Vec::new();
    for item in list {
        match item.as_str() {
            Some(name) => platforms.push(name.to_owned()),
            None => {
                return Err(format!(
                    "platforms must hold strings, got a JSON {}",
                    json_type(item)
                ));
            }
        }
    }
    let known: Vec<String> = input_validation::hosts()
        .into_iter()
        .map(|(name, _)| name.to_owned())
        .collect();
    let unknown: Vec<String> = platforms
        .iter()
        .filter(|name| !known.contains(name))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "unknown platforms {}; accepted {}",
            quoted(&unknown),
            quoted(&known)
        ));
    }
    for (index, name) in platforms.iter().enumerate() {
        if platforms.iter().take(index).any(|earlier| earlier == name) {
            return Err(format!(
                "platforms lists '{name}' twice; list each platform once"
            ));
        }
    }
    Ok(platforms)
}

/// Checks the workflow inputs read through `get`.
///
/// # Errors
/// Returns the first input that is missing or malformed.
#[inline]
pub fn validate<F>(get: F) -> Result<Validated, String>
where
    F: Fn(&str) -> String,
{
    let scope_text = get("DX_SCOPE");
    let patterns: Vec<&str> = scope_text.split_whitespace().collect();
    if patterns.is_empty() {
        return Err("scope must name at least one target pattern".into());
    }
    for pattern in &patterns {
        if !is_pattern(pattern) {
            return Err(format!(
                "scope holds '{pattern}', which is not a target pattern; \
                 write patterns such as //pkg/... or //pkg:target"
            ));
        }
    }
    let scope = patterns.join(" ");
    let task = get("DX_TASK");
    if !TASKS.contains(&task.as_str()) {
        let tasks: Vec<String> = TASKS.iter().map(|name| (*name).to_owned()).collect();
        return Err(format!(
            "task must be one of {}, got '{task}'",
            quoted(&tasks)
        ));
    }
    let platforms = parse_platforms(&get("DX_PLATFORMS"))?;
    let displays = get("DX_DISPLAYS");
    if !displays.is_empty() && !DISPLAYS.contains(&displays.as_str()) {
        let shown: Vec<String> = DISPLAYS.iter().map(|name| (*name).to_owned()).collect();
        return Err(format!(
            "displays must be one of {}, got '{displays}'",
            quoted(&shown)
        ));
    }
    let timeout = get("DX_TEST_TIMEOUT");
    if timeout.is_empty() || !timeout.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(format!(
            "test_timeout must be whole seconds, got '{timeout}'"
        ));
    }
    let flags_text = get("DX_FLAGS");
    let flag_list: Vec<&str> = flags_text.split_whitespace().collect();
    for flag in &flag_list {
        if !is_flag(flag) {
            return Err(format!(
                "flags holds '{flag}'; only --//label=value and --config=name are accepted"
            ));
        }
    }
    let flags = flag_list.join(" ");
    let relocate_text = get("DX_RELOCATE");
    if !["", "true", "false"].contains(&relocate_text.as_str()) {
        return Err(format!(
            "relocate must be true or false, got '{relocate_text}'"
        ));
    }
    if relocate_text == "true" && !["test", "build"].contains(&task.as_str()) {
        return Err("relocate supports test and build".to_owned());
    }
    let relocate = if relocate_text == "true" {
        "true"
    } else {
        "false"
    };
    let platforms_json = json!(platforms).to_string();
    Ok(Validated {
        outputs: vec![
            ("scope".into(), scope.clone()),
            ("task".into(), task.clone()),
            ("test_timeout".into(), timeout),
            ("flags".into(), flags),
            ("relocate".into(), relocate.into()),
        ],
        summary: format!("evidence inputs accepted: {task} {scope} on {platforms_json}"),
    })
}
