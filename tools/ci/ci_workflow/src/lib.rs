use serde_json::Value;
use std::sync::OnceLock;

use dx_testing::read_runfiles;

static NULL: Value = Value::Null;

#[inline]
pub fn parse(name: &str, text: &str) -> Result<Value, String> {
    yaml_serde::from_str(text)
        .map_err(|error| format!("{name} is not valid workflow YAML: {error}"))
}

#[inline]
pub fn document(path: &str) -> Result<Value, String> {
    parse(path, &read_runfiles(path))
}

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

#[must_use]
#[inline]
pub fn jobs_of(document: &Value) -> Vec<(&str, &Value)> {
    document
        .get("jobs")
        .and_then(Value::as_object)
        .map(|jobs| jobs.iter().map(|(id, job)| (id.as_str(), job)).collect())
        .unwrap_or_default()
}

#[must_use]
#[inline]
pub fn steps_of(job: &Value) -> &[Value] {
    job.get("steps")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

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

#[inline]
pub fn job(path: &str, name: &str) -> Result<Value, String> {
    let document = document(path)?;
    let jobs = document.get("jobs").unwrap_or(&NULL);
    jobs.get(name)
        .filter(|found| found.is_object())
        .cloned()
        .ok_or_else(|| format!("{path} names no {name:?} job: {jobs}"))
}

#[inline]
pub fn steps(path: &str, name: &str) -> Result<Vec<Value>, String> {
    job(path, name)?
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| format!("{path} job {name} declares no steps"))
}

#[inline]
pub fn scripts(path: &str, name: &str) -> Result<String, String> {
    Ok(steps(path, name)?
        .iter()
        .filter_map(|step| step.get("run").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n"))
}

#[inline]
pub fn text_at(value: &Value, what: &str) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{what} is not a string: {value}"))
}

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

#[inline]
pub fn triggers(path: &str) -> Result<Value, String> {
    let document = document(path)?;
    if let Some(on) = document.get("on").filter(|on| on.is_object()) {
        return Ok(on.clone());
    }
    Ok(document.get("true").cloned().unwrap_or(Value::Null))
}

#[inline]
pub fn workflow_call(path: &str) -> Result<Value, String> {
    triggers(path)?
        .get("workflow_call")
        .filter(|found| found.is_object())
        .cloned()
        .ok_or_else(|| format!("{path} declares no on.workflow_call"))
}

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
