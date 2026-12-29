use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::expression::{Outcome, calls_any, evaluate};
use crate::{jobs_of, swallows, triggers_of};

const NOT_AUTOMATIC: [&str; 3] = ["repository_dispatch", "workflow_call", "workflow_dispatch"];

const RUNS_AFTER_A_SKIPPED_NEED: [&str; 3] = ["always", "cancelled", "failure"];

const ONLY_GITHUB_SHOWS: [&str; 3] = ["disabled", "event", "green run"];

type Workflow = (String, Value);

#[must_use]
#[inline]
pub fn called_workflow(job: &Value) -> Option<&str> {
    job.get("uses")?.as_str()?.strip_prefix("./")
}

fn automatic_events(document: &Value) -> Vec<&str> {
    triggers_of(document)
        .as_object()
        .into_iter()
        .flatten()
        .map(|(trigger, _)| trigger.as_str())
        .filter(|trigger| !NOT_AUTOMATIC.contains(trigger))
        .collect()
}

fn needs(job: &Value) -> Vec<&str> {
    match job.get("needs") {
        Some(Value::String(name)) => vec![name.as_str()],
        Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn condition(job: &Value) -> Option<String> {
    match *job.get("if")? {
        Value::String(ref text) => Some(text.clone()),
        ref other => Some(other.to_string()),
    }
}

fn never_true(condition: &str, event: Option<&str>) -> Result<bool, String> {
    let context = |name: &str| match (name, event) {
        ("github.event_name", Some(event)) => Outcome::Known(Value::String(event.to_owned())),
        _ if name.starts_with("vars.") => Outcome::Known(Value::String(String::new())),
        _ => Outcome::Unknown,
    };
    Ok(evaluate(condition, &context)?.truth() == Some(false))
}

fn jobs_that_never_run<'doc>(
    document: &'doc Value,
    event: Option<&str>,
) -> Result<BTreeSet<&'doc str>, String> {
    let mut off = BTreeSet::new();
    let mut follows_needs = Vec::new();
    for (name, job) in jobs_of(document) {
        let condition = condition(job);
        let text = condition.as_deref().unwrap_or("true");
        let read = |error| format!("job {name}: {error}");
        if never_true(text, event).map_err(read)? {
            let _: bool = off.insert(name);
        } else if !calls_any(text, &RUNS_AFTER_A_SKIPPED_NEED).map_err(read)? {
            follows_needs.push((name, needs(job)));
        }
    }
    loop {
        let before = off.len();
        for &(name, ref needed) in &follows_needs {
            if needed.iter().any(|need| off.contains(need)) {
                let _: bool = off.insert(name);
            }
        }
        if off.len() == before {
            return Ok(off);
        }
    }
}

struct Call<'doc> {
    event: &'doc str,
    job: &'doc Value,
    workflow: &'doc str,
}

fn calls<'doc>(
    workflows: &'doc [Workflow],
    runs: &BTreeSet<(&'doc str, &'doc str)>,
) -> Result<Vec<Call<'doc>>, String> {
    let mut found = Vec::new();
    for (path, document) in workflows {
        for &(_, event) in runs.iter().filter(|run| run.0 == path) {
            let off = jobs_that_never_run(document, Some(event))
                .map_err(|error| format!("{path} {error}"))?;
            found.extend(
                jobs_of(document)
                    .into_iter()
                    .filter(|&(name, _)| !off.contains(name))
                    .filter_map(|(_, job)| {
                        Some(Call {
                            event,
                            job,
                            workflow: called_workflow(job)?,
                        })
                    }),
            );
        }
    }
    Ok(found)
}

#[inline]
pub fn automatic_runs(workflows: &[Workflow]) -> Result<BTreeSet<(&str, &str)>, String> {
    let mut found: BTreeSet<(&str, &str)> = workflows
        .iter()
        .flat_map(|(path, document)| {
            automatic_events(document)
                .into_iter()
                .map(|event| (path.as_str(), event))
        })
        .collect();
    loop {
        let before = found.len();
        let called = calls(workflows, &found)?;
        found.extend(called.into_iter().map(|call| (call.workflow, call.event)));
        if found.len() == before {
            return Ok(found);
        }
    }
}

fn inputs_set(calls: &[Call<'_>]) -> BTreeSet<(String, String)> {
    calls
        .iter()
        .filter_map(|call| Some((call.workflow, call.job.get("with")?.as_object()?)))
        .flat_map(|(path, with)| {
            with.iter()
                .filter(|&(_, value)| value == &Value::Bool(true))
                .map(move |(input, _)| (path.to_owned(), input.clone()))
        })
        .collect()
}

fn inputs_off_by_default(document: &Value) -> BTreeSet<String> {
    let triggers = triggers_of(document);
    ["workflow_call", "workflow_dispatch"]
        .into_iter()
        .filter_map(|trigger| triggers.get(trigger)?.get("inputs")?.as_object())
        .flatten()
        .filter(|&(_, input)| {
            input.get("type").and_then(Value::as_str) == Some("boolean")
                && input.get("default") != Some(&Value::Bool(true))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

enum Hosts {
    Chosen,
    ChosenWithout(BTreeSet<String>),
    Listed(BTreeSet<String>),
}

fn is_expression(value: &Value) -> bool {
    value.as_str().is_some_and(|text| text.contains("${{"))
}

fn literal_list(value: &Value) -> Result<Option<Vec<Value>>, String> {
    let list = match *value {
        Value::String(ref text) => match evaluate(text, &|_| Outcome::Unknown)? {
            Outcome::Known(Value::Array(items)) => items,
            _ => return Ok(None),
        },
        Value::Array(ref items) => items.clone(),
        ref other => return Err(format!("{other} is not a list")),
    };
    let chosen = list
        .iter()
        .any(|item| is_expression(item) || item.get("platform").is_some_and(is_expression));
    Ok((!chosen).then_some(list))
}

fn hosts_of(job: &Value) -> Result<Option<Hosts>, String> {
    let Some(matrix) = job.pointer("/strategy/matrix") else {
        return Ok(None);
    };
    if matrix.is_string() {
        return Ok(Some(Hosts::Chosen));
    }
    let entries = |key: &str| matrix.get(key).map_or(Ok(Some(Vec::new())), literal_list);
    let named = |legs: &[Value]| -> BTreeSet<String> {
        legs.iter()
            .filter_map(|entry| entry.get("platform")?.as_str())
            .map(str::to_owned)
            .collect()
    };
    let axis = matrix.get("platform").map(literal_list).transpose()?;
    let Some(included) = entries("include")? else {
        return Ok(Some(Hosts::Chosen));
    };
    let included = named(&included);
    if axis.is_none() && included.is_empty() {
        return Ok(None);
    }
    let Some(excluded) = entries("exclude")? else {
        return Ok(Some(Hosts::Chosen));
    };
    let excluded = named(&excluded);
    let Some(listed) = axis.unwrap_or(Some(Vec::new())) else {
        return Ok(Some(Hosts::ChosenWithout(
            excluded.difference(&included).cloned().collect(),
        )));
    };
    let mut hosts: BTreeSet<String> = listed
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    hosts.retain(|host| !excluded.contains(host));
    hosts.extend(included);
    Ok(Some(Hosts::Listed(hosts)))
}

#[inline]
pub fn switched_off(workflows: &[Workflow], every_host: &[&str]) -> Result<Vec<Value>, String> {
    let automatic = automatic_runs(workflows)?;
    let set = inputs_set(&calls(workflows, &automatic)?);
    let mut found = Vec::new();
    for (path, document) in workflows {
        let mut events: Vec<Option<&str>> = automatic
            .iter()
            .filter(|run| run.0 == path)
            .map(|&(_, event)| Some(event))
            .collect();
        if events.is_empty() {
            found.push(json!({"off": "trigger", "workflow": path}));
            events.push(None);
        }
        let off = events
            .into_iter()
            .map(|event| jobs_that_never_run(document, event))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{path} {error}"))?;
        for (job, body) in jobs_of(document) {
            if off.iter().all(|jobs| jobs.contains(job)) {
                found.push(json!({"off": "job", "workflow": path, "job": job}));
            }
            match hosts_of(body).map_err(|error| format!("{path} job {job}: {error}"))? {
                None => {}
                Some(Hosts::Chosen) => {
                    found.push(json!({"off": "host choice", "workflow": path, "job": job}));
                }
                Some(Hosts::ChosenWithout(excluded)) => {
                    found.push(json!({"off": "host choice", "workflow": path, "job": job}));
                    let missing: Vec<&str> = every_host
                        .iter()
                        .copied()
                        .filter(|&host| excluded.contains(host))
                        .collect();
                    if !missing.is_empty() {
                        found.push(
                            json!({"off": "hosts", "workflow": path, "job": job, "hosts": missing}),
                        );
                    }
                }
                Some(Hosts::Listed(hosts)) => {
                    let missing: Vec<&str> = every_host
                        .iter()
                        .copied()
                        .filter(|&host| !hosts.contains(host))
                        .collect();
                    if !missing.is_empty() {
                        found.push(
                            json!({"off": "hosts", "workflow": path, "job": job, "hosts": missing}),
                        );
                    }
                }
            }
        }
        for (job, step) in swallows(document) {
            found.push(step.map_or_else(
                || json!({"off": "failure", "workflow": path, "job": job}),
                |step| json!({"off": "failure", "workflow": path, "job": job, "step": step}),
            ));
        }
        for input in inputs_off_by_default(document) {
            if !set.contains(&(path.clone(), input.clone())) {
                found.push(json!({"off": "input", "workflow": path, "input": input}));
            }
        }
    }
    Ok(found)
}

#[must_use]
#[inline]
pub fn only_github_shows(entry: &Value) -> bool {
    entry
        .get("off")
        .and_then(Value::as_str)
        .is_some_and(|off| ONLY_GITHUB_SHOWS.contains(&off))
}

#[must_use]
#[inline]
pub fn stays_off(entry: &Value) -> bool {
    entry.get("stays_off") == Some(&Value::Bool(true))
}

fn without_the_reason(entry: &Value) -> Value {
    let mut thing = entry.clone();
    if let Some(fields) = thing.as_object_mut() {
        fields.retain(|key, _| !["issue", "reason", "stays_off"].contains(&key.as_str()));
    }
    thing
}

#[must_use]
#[inline]
pub fn unexplained(listed: &[Value]) -> Vec<String> {
    let mut problems = Vec::new();
    for entry in listed {
        let thing = without_the_reason(entry);
        if entry
            .get("reason")
            .and_then(Value::as_str)
            .is_none_or(|text| text.trim().is_empty())
        {
            problems.push(format!("{thing} has no reason"));
        }
        let waits = entry.get("issue").map(|issue| issue.as_u64() > Some(0));
        if !matches!(
            (waits, stays_off(entry)),
            (Some(true), false) | (None, true)
        ) {
            problems.push(format!(
                "{thing} needs either an open issue or \"stays_off\": true"
            ));
        }
    }
    problems
}

#[must_use]
#[inline]
pub fn mismatches(listed: &[Value], found: &[Value]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut unlisted = found.to_vec();
    for entry in listed {
        let thing = without_the_reason(entry);
        match unlisted.iter().position(|candidate| *candidate == thing) {
            Some(at) => drop(unlisted.remove(at)),
            None => problems.push(format!("{thing} is listed but not off")),
        }
    }
    problems.extend(
        unlisted
            .iter()
            .map(|thing| format!("{thing} is off but not listed")),
    );
    problems
}
