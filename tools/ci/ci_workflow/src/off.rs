use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::{jobs_of, swallows, triggers_of};

const NOT_AUTOMATIC: [&str; 3] = ["repository_dispatch", "workflow_call", "workflow_dispatch"];

type Workflow = (String, Value);

#[must_use]
#[inline]
pub fn called_workflow(job: &Value) -> Option<&str> {
    job.get("uses")?.as_str()?.strip_prefix("./")
}

fn starts_itself(document: &Value) -> bool {
    triggers_of(document).as_object().is_some_and(|triggers| {
        triggers
            .keys()
            .any(|trigger| !NOT_AUTOMATIC.contains(&trigger.as_str()))
    })
}

fn calls<'doc>(
    workflows: &'doc [Workflow],
    callers: &BTreeSet<&str>,
) -> Vec<(&'doc str, &'doc Value)> {
    workflows
        .iter()
        .filter(|&(path, _)| callers.contains(path.as_str()))
        .flat_map(|(_, document)| jobs_of(document))
        .filter_map(|(_, job)| Some((called_workflow(job)?, job)))
        .collect()
}

fn reached(workflows: &[Workflow]) -> BTreeSet<&str> {
    let mut found: BTreeSet<&str> = workflows
        .iter()
        .filter(|&(_, document)| starts_itself(document))
        .map(|(path, _)| path.as_str())
        .collect();
    loop {
        let before = found.len();
        let called = calls(workflows, &found);
        found.extend(called.into_iter().map(|(path, _)| path));
        if found.len() == before {
            return found;
        }
    }
}

fn inputs_set(workflows: &[Workflow], callers: &BTreeSet<&str>) -> BTreeSet<(String, String)> {
    calls(workflows, callers)
        .into_iter()
        .filter_map(|(path, job)| Some((path, job.get("with")?.as_object()?)))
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
    Listed(BTreeSet<String>),
}

fn listed(axis: &Value) -> Hosts {
    let literal = match *axis {
        Value::String(ref text) => text
            .strip_prefix("${{ fromJSON('")
            .and_then(|rest| rest.strip_suffix("') }}"))
            .and_then(|json| serde_json::from_str(json).ok()),
        ref other => Some(other.clone()),
    };
    match literal {
        Some(Value::Array(hosts)) => Hosts::Listed(
            hosts
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        ),
        _ => Hosts::Chosen,
    }
}

fn hosts_of(job: &Value) -> Option<Hosts> {
    let matrix = job.pointer("/strategy/matrix")?;
    if matrix.is_string() {
        return Some(Hosts::Chosen);
    }
    let platforms = |key: &str| -> BTreeSet<String> {
        matrix
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.get("platform")?.as_str())
            .map(str::to_owned)
            .collect()
    };
    let included = platforms("include");
    let axis = matrix.get("platform").map(listed);
    if axis.is_none() && included.is_empty() {
        return None;
    }
    let mut hosts = match axis {
        Some(Hosts::Chosen) => return Some(Hosts::Chosen),
        Some(Hosts::Listed(hosts)) => hosts,
        None => BTreeSet::new(),
    };
    hosts.extend(included);
    let excluded = platforms("exclude");
    hosts.retain(|host| !excluded.contains(host));
    Some(Hosts::Listed(hosts))
}

#[must_use]
#[inline]
pub fn switched_off(workflows: &[Workflow], every_host: &[&str]) -> Vec<Value> {
    let automatic = reached(workflows);
    let set = inputs_set(workflows, &automatic);
    let mut found = Vec::new();
    for (path, document) in workflows {
        if !automatic.contains(path.as_str()) {
            found.push(json!({"off": "trigger", "workflow": path}));
        }
        for (job, body) in jobs_of(document) {
            match hosts_of(body) {
                None => {}
                Some(Hosts::Chosen) => {
                    found.push(json!({"off": "host choice", "workflow": path, "job": job}));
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
    found
}
