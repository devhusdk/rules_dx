use serde_json::Value;
use std::sync::OnceLock;

use dx_testing::read_runfiles;

mod expression;
mod off;

pub use expression::{Outcome, evaluate, string_of, truthy};
pub use off::{
    automatic_runs, called_workflow, mismatches, only_github_shows, stays_off, switched_off,
    unexplained,
};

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

#[must_use]
#[inline]
pub fn triggers_of(document: &Value) -> &Value {
    document
        .get("on")
        .filter(|on| on.is_object())
        .or_else(|| document.get("true"))
        .unwrap_or(&NULL)
}

#[inline]
pub fn triggers(path: &str) -> Result<Value, String> {
    Ok(triggers_of(&document(path)?).clone())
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

#[must_use]
#[inline]
pub fn swallows(document: &Value) -> Vec<(String, Option<String>)> {
    let mut found = Vec::new();
    for (id, job) in jobs_of(document) {
        if job.get("continue-on-error").is_some() {
            found.push((id.to_owned(), None));
        }
        for step in steps_of(job) {
            if step.get("continue-on-error").is_none() {
                continue;
            }
            let label = ["name", "uses", "run"]
                .into_iter()
                .find_map(|key| Some((key, step.get(key)?.as_str()?)))
                .map_or("", |(key, text)| match key {
                    "uses" => text.split('@').next().unwrap_or(text),
                    _ => text,
                });
            found.push((id.to_owned(), Some(label.to_owned())));
        }
    }
    found
}
