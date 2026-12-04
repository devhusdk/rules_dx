//! Renders the coverage summary comment of one CI cell.

use clap as _;
use core::fmt::Write as _;
use serde_json::Value;

#[cfg(test)]
mod lib_tests;

const MAX_SOURCE_LINES: usize = 200;

/// Profile ids read from each cell.
pub const PROFILE_IDS: [&str; 2] = ["build", "test"];

/// Everything one coverage cell reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    changed_lines: String,
    dx_rc: Option<String>,
    events: String,
    invocation_id: String,
    platform: String,
    profiles: Vec<(String, String)>,
    run: Run,
}

/// The workflow run that produced the cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    repository: String,
    run_id: String,
    server_url: String,
    sha: String,
}

impl Inputs {
    /// Collects the step outputs of one cell.
    #[inline]
    #[must_use]
    pub const fn new(
        platform: String,
        invocation_id: String,
        run: Run,
        dx_rc: Option<String>,
        events: String,
        changed_lines: String,
        profiles: Vec<(String, String)>,
    ) -> Self {
        Self {
            changed_lines,
            dx_rc,
            events,
            invocation_id,
            platform,
            profiles,
            run,
        }
    }
}

impl Run {
    /// Names the workflow run.
    #[inline]
    #[must_use]
    pub const fn new(sha: String, server_url: String, repository: String, run_id: String) -> Self {
        Self {
            repository,
            run_id,
            server_url,
            sha,
        }
    }
}

fn cell(platform: &str, invocation_id: &str) -> String {
    let cell = if invocation_id.is_empty() {
        format!("coverage {platform}")
    } else {
        format!("coverage {platform} {invocation_id}")
    };
    one_line(&cell).replace('<', "&lt;").replace('>', "&gt;")
}

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace("```", "'''")
}

fn marker(cell: &str) -> String {
    format!("<!-- dx-coverage-summary: {cell} -->")
}

fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn events(ndjson: &str) -> Vec<Value> {
    ndjson
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

fn gate_line(events: &[Value]) -> Option<String> {
    let below = events
        .iter()
        .find(|event| event["event"] == "error" && event["code"] == "coverage_below_minimum");
    if let Some(event) = below {
        return Some(text(&event["message"]));
    }
    events
        .iter()
        .find(|event| {
            event["event"] == "coverage" && event["result"] == "pass" && !event["minimum"].is_null()
        })
        .map(|event| {
            format!(
                "coverage {}/{} lines meets minimum {}% in cell {}",
                text(&event["covered_lines"]),
                text(&event["eligible_lines"]),
                text(&event["minimum"]),
                text(&event["cell"]),
            )
        })
}

fn source_lines(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter(|event| {
            event["code"] == "coverage_sources" || event["code"] == "coverage_sources_incomplete"
        })
        .take(MAX_SOURCE_LINES)
        .map(|event| {
            one_line(&format!(
                "{}: {}",
                text(&event["code"]),
                text(&event["message"])
            ))
        })
        .collect()
}

fn clock(micros: i64) -> String {
    let seconds = micros.div_euclid(1_000_000).max(0);
    format!("{}m{:02}s", seconds.div_euclid(60), seconds.rem_euclid(60))
}

fn percent_of(part: i64, whole: i64) -> i64 {
    part.saturating_mul(100)
        .checked_div(whole)
        .unwrap_or(0)
        .clamp(0, 100)
}

fn profile_line(id: &str, profile: &Value) -> Option<String> {
    let cache = profile.get("cache").filter(|cache| !cache.is_null())?;
    let actions = cache["actions"].as_i64().filter(|actions| *actions > 0)?;
    let remote = cache["remote_hits"].as_i64()?;
    let disk = cache["disk_hits"].as_i64()?;
    let wall = profile["wall_micros"].as_i64()?;
    let critical = profile["critical_path_micros"].as_i64()?;
    Some(format!(
        "{id}: {}% cache hits (remote {}%, disk {}%), {}, critical path {}",
        text(&cache["hit_percent"]),
        percent_of(remote, actions),
        percent_of(disk, actions),
        clock(wall),
        clock(critical),
    ))
}

fn profile_lines(profiles: &[(String, String)]) -> Vec<String> {
    let mut lines = Vec::new();
    for entry in profiles {
        let (id, body) = (&entry.0, &entry.1);
        for profile in serde_json::Deserializer::from_str(body).into_iter::<Value>() {
            let Ok(parsed) = profile else { break };
            lines.extend(profile_line(id, &parsed));
        }
    }
    lines
}

fn fenced(body: &mut String, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    body.push_str("```text\n");
    for line in lines {
        body.push_str(line);
        body.push('\n');
    }
    body.push_str("```\n\n");
}

/// Renders the comment body of one cell.
#[inline]
#[must_use]
pub fn render(inputs: &Inputs) -> String {
    let cell = cell(&inputs.platform, &inputs.invocation_id);
    let dx_rc = inputs
        .dx_rc
        .as_deref()
        .map_or("unknown", str::trim_end)
        .to_owned();
    let events = events(&inputs.events);
    let changed_line = inputs
        .changed_lines
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(
            "not run (dx.toml sets no [coverage] min_changed_lines, or coverage stopped first)",
        );
    let status = if dx_rc == "0" { "PASS" } else { "FAIL" };
    let run = &inputs.run;
    let mut body = String::new();
    body.push_str(&marker(&cell));
    body.push('\n');
    write!(
        body,
        "## Coverage summary \u{2014} {cell} \u{2014} {status}\n\n"
    )
    .unwrap_or_default();
    write!(
        body,
        "Analyzed revision: `{}` | Run: {}/{}/actions/runs/{} | Cell: `{cell}`.\n\n",
        run.sha, run.server_url, run.repository, run.run_id
    )
    .unwrap_or_default();
    if let Some(line) = gate_line(&events) {
        body.push_str(&line);
        body.push_str("\n\n");
    }
    fenced(&mut body, &source_lines(&events));
    fenced(&mut body, &profile_lines(&inputs.profiles));
    write!(
        body,
        "Gate exit: {dx_rc} (comment never changes this outcome).\n\n"
    )
    .unwrap_or_default();
    write!(body, "Changed-line gate: {}\n\n", one_line(changed_line)).unwrap_or_default();
    write!(
        body,
        "LCOV: Bazel-owned combined report for this cell (see workflow run {}).\n\n",
        run.run_id
    )
    .unwrap_or_default();
    body.push_str("Scope: per-cell exact counts only; no cross-cell union, no averaged percentages, no rounding up. Codecov stays opt-in only, never required.\n\n");
    body.push_str("Findings outside the diff stay in counts only; no invented review locations.\n");
    body
}
