//! The ci workflow crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use serde_json::Value;
use std::sync::OnceLock;

use dx_testing::read_runfiles;

static NULL: Value = Value::Null;

/// Implements parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(name: &str, text: &str) -> Result<Value, String> {
    yaml_serde::from_str(text)
        .map_err(|error| format!("{name} is not valid workflow YAML: {error}"))
}

/// Implements document.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn document(path: &str) -> Result<Value, String> {
    parse(path, &read_runfiles(path))
}

/// Implements all.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn all() -> Result<Vec<(String, Value)>, String> {
    type Parsed = Result<Vec<(String, Value)>, String>;
    static PARSED: OnceLock<Parsed> = OnceLock::new();
    PARSED
        .get_or_init(|| {
            dx_testing::workflow_files()
                .into_iter()
                .map(|path| {
                    let document = document(&path)?;
                    Ok((path, document))
                })
                .collect()
        })
        .clone()
}

/// Implements jobs of.
#[must_use]
#[inline]
pub fn jobs_of(document: &Value) -> Vec<(&str, &Value)> {
    document
        .get("jobs")
        .and_then(Value::as_object)
        .map(|jobs| jobs.iter().map(|(id, job)| (id.as_str(), job)).collect())
        .unwrap_or_default()
}

/// Implements steps of.
#[must_use]
#[inline]
pub fn steps_of(job: &Value) -> &[Value] {
    job.get("steps")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Implements step code.
#[must_use]
#[inline]
pub fn step_code(step: &Value) -> Vec<&str> {
    let mut code = Vec::new();
    if let Some(run) = step.get("run").and_then(Value::as_str) {
        code.push(run);
    }
    let is_script = step
        .get("uses")
        .and_then(Value::as_str)
        .is_some_and(|uses| uses.starts_with("actions/github-script@"));
    if is_script && let Some(script) = step.pointer("/with/script").and_then(Value::as_str) {
        code.push(script);
    }
    code
}

/// Implements effective permissions.
#[must_use]
#[inline]
pub fn effective_permissions<'a>(document: &'a Value, job: &'a Value) -> &'a Value {
    job.get("permissions")
        .or_else(|| document.get("permissions"))
        .unwrap_or(&NULL)
}

/// Implements matrix keys.
#[must_use]
#[inline]
pub fn matrix_keys(job: &Value) -> Vec<String> {
    let Some(matrix) = job.pointer("/strategy/matrix").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = matrix
        .keys()
        .filter(|key| key.as_str() != "include" && key.as_str() != "exclude")
        .cloned()
        .collect();
    for entry in matrix
        .get("include")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        keys.extend(
            entry
                .as_object()
                .into_iter()
                .flat_map(|map| map.keys().cloned()),
        );
    }
    keys
}

/// Implements matrix refs.
#[inline]
pub fn matrix_refs(value: &Value, found: &mut Vec<String>) {
    match *value {
        Value::String(ref text) => {
            for expression in text.split("${{").skip(1) {
                let body = expression.split("}}").next().unwrap_or_default();
                for (at, _) in body.match_indices("matrix.") {
                    let Some((head, tail)) = body.split_at_checked(at) else {
                        continue;
                    };
                    let before = head.chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-')) {
                        continue;
                    }
                    let Some(rest) = tail.strip_prefix("matrix.") else {
                        continue;
                    };
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
                        .collect();
                    if !name.is_empty() {
                        found.push(name);
                    }
                }
            }
        }
        Value::Array(ref items) => items.iter().for_each(|item| matrix_refs(item, found)),
        Value::Object(ref map) => map.values().for_each(|item| matrix_refs(item, found)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Implements job.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn job(path: &str, name: &str) -> Result<Value, String> {
    let document = document(path)?;
    let jobs = document.get("jobs").unwrap_or(&NULL);
    jobs.get(name)
        .filter(|found| found.is_object())
        .cloned()
        .ok_or_else(|| format!("{path} names no {name:?} job: {jobs}"))
}

/// Implements steps.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn steps(path: &str, name: &str) -> Result<Vec<Value>, String> {
    job(path, name)?
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| format!("{path} job {name} declares no steps"))
}

/// Implements scripts.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn scripts(path: &str, name: &str) -> Result<String, String> {
    Ok(steps(path, name)?
        .iter()
        .filter_map(|step| step.get("run").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Implements text at.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn text_at(value: &Value, what: &str) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{what} is not a string: {value}"))
}

/// Implements jobs.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn jobs(path: &str) -> Result<Vec<(String, Value)>, String> {
    let document = document(path)?;
    let found = document
        .get("jobs")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{path} declares no jobs"))?;
    Ok(found
        .iter()
        .map(|(id, job)| (id.clone(), job.clone()))
        .collect())
}

/// Implements triggers.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn triggers(path: &str) -> Result<Value, String> {
    let document = document(path)?;
    if let Some(on) = document.get("on").filter(|on| on.is_object()) {
        return Ok(on.clone());
    }
    Ok(document.get("true").cloned().unwrap_or(Value::Null))
}

/// Implements workflow call.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn workflow_call(path: &str) -> Result<Value, String> {
    triggers(path)?
        .get("workflow_call")
        .filter(|found| found.is_object())
        .cloned()
        .ok_or_else(|| format!("{path} declares no on.workflow_call"))
}

/// Implements called workflow.
#[must_use]
#[inline]
pub fn called_workflow(uses: &str) -> Option<String> {
    if !uses.contains("/.github/workflows/") {
        return None;
    }
    let pinned = uses.split('@').next().unwrap_or(uses);
    Some(pinned.rsplit('/').next().unwrap_or(pinned).to_owned())
}

/// Implements reusable calls.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn reusable_calls(path: &str) -> Result<Vec<(String, String, Value)>, String> {
    Ok(jobs(path)?
        .into_iter()
        .filter_map(|(id, job)| {
            let called = called_workflow(job.get("uses")?.as_str()?)?;
            Some((id, called, job))
        })
        .collect())
}

/// Implements strings.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn strings(path: &str) -> Result<Vec<String>, String> {
    fn walk(value: &Value, out: &mut Vec<String>) {
        match *value {
            Value::String(ref text) => out.push(text.clone()),
            Value::Array(ref items) => items.iter().for_each(|item| walk(item, out)),
            Value::Object(ref map) => map.values().for_each(|item| walk(item, out)),
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
    let mut out = Vec::new();
    walk(&document(path)?, &mut out);
    Ok(out)
}

/// Implements swallows.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn swallows(path: &str) -> Result<Vec<(String, String, String)>, String> {
    let mut found = Vec::new();
    for (id, job) in jobs(path)? {
        if job.get("continue-on-error").is_some() {
            found.push((id.clone(), String::new(), "continue-on-error".to_owned()));
        }
        let Some(steps) = job.get("steps").and_then(Value::as_array) else {
            continue;
        };
        for step in steps {
            let label = step
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| step.get("uses").and_then(Value::as_str))
                .unwrap_or_default()
                .to_owned();
            if step.get("continue-on-error").is_some() {
                found.push((id.clone(), label.clone(), "continue-on-error".to_owned()));
            }
            if step
                .get("run")
                .and_then(Value::as_str)
                .is_some_and(|run| run.contains("|| true"))
            {
                found.push((id.clone(), label, "|| true".to_owned()));
            }
        }
    }
    Ok(found)
}
