use core::num::NonZeroUsize;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use dx_http::Method;
use dx_http::github::GitHub;
use serde_json::{Value, json};

const EVENTS_ON_MAIN: [&str; 2] = ["push", "schedule"];

const EVENTS_ON_PULL_REQUESTS: [&str; 2] = ["pull_request", "pull_request_target"];

const MINUTES_PER_WEEK: u32 = 7 * 24 * 60;

const PUSH_LIMIT: TimeDelta = TimeDelta::days(7);

pub(crate) type Users = BTreeMap<u64, BTreeSet<String>>;

fn get(github: &GitHub, path: &str) -> Result<Value, String> {
    let url = github.repo_url(path).map_err(|error| error.to_string())?;
    get_url(github, &url)
}

pub(crate) fn get_url(github: &GitHub, url: &str) -> Result<Value, String> {
    let response = github
        .send(Method::Get, url, None)
        .map_err(|error| error.to_string())?;
    if response.status != 200 {
        return Err(format!("HTTP {} from {url}", response.status));
    }
    serde_json::from_slice(&response.body).map_err(|error| format!("{url}: {error}"))
}

pub(crate) fn text<'reply>(
    reply: &'reply Value,
    key: &str,
    path: &str,
) -> Result<&'reply str, String> {
    reply
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{path}: GitHub gives no {key}"))
}

fn page<'reply>(
    reply: &'reply Value,
    key: &str,
    path: &str,
) -> Result<(u64, &'reply [Value]), String> {
    let total = reply.get("total_count").and_then(Value::as_u64);
    let items = reply.get(key).and_then(Value::as_array);
    total
        .zip(items)
        .map(|(count, list)| (count, list.as_slice()))
        .ok_or_else(|| format!("{path}: GitHub gives no {key} with a total_count"))
}

fn workflow_states(github: &GitHub) -> Result<BTreeMap<String, String>, String> {
    let mut states = BTreeMap::new();
    let mut seen = 0;
    for number in 1_u32.. {
        let path = format!("/actions/workflows?per_page=100&page={number}");
        let reply = get(github, &path)?;
        let (total, workflows) = page(&reply, "workflows", &path)?;
        for workflow in workflows {
            let file = text(workflow, "path", &path)?.to_owned();
            drop(states.insert(file, text(workflow, "state", &path)?.to_owned()));
            seen += 1;
        }
        if seen >= total {
            break;
        }
        if workflows.is_empty() {
            return Err(format!("{path}: GitHub lists {seen} of {total} workflows"));
        }
    }
    Ok(states)
}

fn runs(github: &GitHub, workflow: &str, query: &str) -> Result<(u64, Option<String>), String> {
    let file = workflow.rsplit('/').next().unwrap_or(workflow);
    let path = format!("/actions/workflows/{file}/runs?per_page=1&{query}");
    let reply = get(github, &path)?;
    let (total, found) = page(&reply, "workflow_runs", &path)?;
    let newest = match found.first() {
        Some(run) => Some(text(run, "created_at", &path)?.to_owned()),
        None if total == 0 => None,
        None => return Err(format!("{path}: GitHub counts {total} runs but lists none")),
    };
    Ok((total, newest))
}

fn cron_field(field: &str, first: u32, last: u32) -> Option<BTreeSet<u32>> {
    let mut values = BTreeSet::new();
    for part in field.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, Some(step.parse::<NonZeroUsize>().ok()?)),
            None => (part, None),
        };
        let (from, to) = if range == "*" {
            (first, last)
        } else if let Some((from, to)) = range.split_once('-') {
            (from.parse().ok()?, to.parse().ok()?)
        } else {
            let from = range.parse().ok()?;
            (from, if step.is_some() { last } else { from })
        };
        if from < first || to > last || from > to {
            return None;
        }
        values.extend((from..=to).step_by(step.map_or(1, NonZeroUsize::get)));
    }
    Some(values)
}

fn minutes_of_the_week(cron: &str) -> Option<BTreeSet<u32>> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    let [minute, hour, "*", "*", weekday] = *fields.as_slice() else {
        return None;
    };
    let minutes = cron_field(minute, 0, 59)?;
    let hours = cron_field(hour, 0, 23)?;
    let mut starts = BTreeSet::new();
    for day in cron_field(weekday, 0, 6)? {
        for start in &hours {
            starts.extend(minutes.iter().map(|at| (day * 24 + start) * 60 + at));
        }
    }
    Some(starts)
}

fn longest_wait(starts: &BTreeSet<u32>) -> Option<TimeDelta> {
    let next_week = starts.first()? + MINUTES_PER_WEEK;
    let following = starts.iter().copied().skip(1).chain([next_week]);
    let longest = starts.iter().zip(following).map(|(at, next)| next - at);
    Some(TimeDelta::minutes(i64::from(longest.max()?)))
}

fn limit(document: &Value, event: &str) -> Result<TimeDelta, String> {
    if event == "push" {
        return Ok(PUSH_LIMIT);
    }
    let mut starts = BTreeSet::new();
    for entry in ci_workflow::triggers_of(document)
        .get(event)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let cron = text(entry, "cron", "a schedule")?;
        starts.extend(minutes_of_the_week(cron).ok_or_else(|| {
            format!("cannot tell how often {cron:?} runs: use numbers, and * for the day of the month and the month")
        })?);
    }
    Ok(longest_wait(&starts).ok_or("a schedule has no cron")? * 2)
}

fn is_green(
    github: &GitHub,
    workflow: &str,
    event: &str,
    since: DateTime<Utc>,
) -> Result<bool, String> {
    let (_, newest) = runs(
        github,
        workflow,
        &format!("branch=main&event={event}&status=success"),
    )?;
    let Some(created) = newest else {
        return Ok(false);
    };
    let created = DateTime::parse_from_rfc3339(&created)
        .map_err(|error| format!("{workflow}: the run date {created:?}: {error}"))?;
    Ok(created >= since)
}

fn issues(listed: &[Value], pending: &[u64]) -> Result<Users, String> {
    let mut named = Users::new();
    for entry in listed.iter().filter(|entry| !ci_workflow::stays_off(entry)) {
        let issue = entry
            .get("issue")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("{entry} names no issue"))?;
        let user = text(entry, "workflow", "off.json")?.to_owned();
        let _: bool = named.entry(issue).or_default().insert(user);
    }
    for &issue in pending {
        let user = "a pending conformance test".to_owned();
        let _: bool = named.entry(issue).or_default().insert(user);
    }
    Ok(named)
}

pub(crate) fn unpublished(prebuilt: &Value) -> Result<Users, String> {
    let mut named = Users::new();
    let Some(listed) = prebuilt.get("unpublished") else {
        return Ok(named);
    };
    let by_tool: BTreeMap<String, BTreeMap<String, u64>> =
        serde_json::from_value(listed.clone())
            .map_err(|error| format!("prebuilt.json unpublished: {error}"))?;
    for (tool, by_platform) in by_tool {
        for (platform, issue) in by_platform {
            let user = format!("the unpublished prebuilt {tool} {platform}");
            let _: bool = named.entry(issue).or_default().insert(user);
        }
    }
    Ok(named)
}

pub(crate) fn closed_issues(github: &GitHub, named: Users) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    for (issue, users) in named {
        let path = format!("/issues/{issue}");
        let reply = get(github, &path)?;
        let state = text(&reply, "state", &path)?;
        let what = if reply.get("pull_request").is_some() {
            "a pull request, not an issue"
        } else if state != "open" {
            state
        } else {
            continue;
        };
        let users = users.into_iter().collect::<Vec<_>>().join(", ");
        problems.push(format!(
            "#{issue} is {what}, but it is the reason for {users}"
        ));
    }
    Ok(problems)
}

pub(crate) fn problems(
    github: &GitHub,
    workflows: &[(String, Value)],
    listed: &[Value],
    pending: &[u64],
    own: &str,
    now: DateTime<Utc>,
) -> Result<Vec<String>, String> {
    let states = workflow_states(github)?;
    let automatic = ci_workflow::automatic_runs(workflows)?;
    let mut problems = Vec::new();
    let mut found = Vec::new();
    for (path, document) in workflows {
        let Some(state) = states.get(path) else {
            problems.push(format!("GitHub does not list {path}"));
            continue;
        };
        let active = state == "active";
        if !active {
            found.push(json!({"off": "disabled", "workflow": path}));
        }
        let runs_by_itself = automatic.iter().any(|run| run.0 == path);
        let has = |event: &str| ci_workflow::triggers_of(document).get(event).is_some();
        for event in EVENTS_ON_MAIN {
            if has(event) {
                let limit = limit(document, event).map_err(|error| format!("{path}: {error}"))?;
                if active && path != own && !is_green(github, path, event, now - limit)? {
                    found.push(json!({"off": "green run", "workflow": path, "event": event}));
                }
            }
        }
        let on_main = EVENTS_ON_MAIN.map(|event| (event, "branch=main&"));
        let on_pull_requests = EVENTS_ON_PULL_REQUESTS.map(|event| (event, ""));
        for (event, branch) in on_main.into_iter().chain(on_pull_requests) {
            if runs_by_itself
                && !has(event)
                && !automatic.contains(&(path.as_str(), event))
                && runs(github, path, &format!("{branch}event={event}"))?.0 > 0
            {
                found.push(json!({"off": "event", "workflow": path, "event": event}));
            }
        }
    }
    let on_github: Vec<Value> = listed
        .iter()
        .filter(|entry| ci_workflow::only_github_shows(entry))
        .cloned()
        .collect();
    problems.extend(ci_workflow::mismatches(&on_github, &found));
    problems.extend(closed_issues(github, issues(listed, pending)?)?);
    Ok(problems)
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod state_tests;
