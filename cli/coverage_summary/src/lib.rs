use clap as _;
use core::fmt::Write as _;
use serde_json::Value;

const MAX_SOURCE_LINES: usize = 200;

pub const PROFILE_IDS: [&str; 2] = ["build", "test"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    changed_lines: String,
    dx_rc: Option<String>,
    invocation_id: String,
    platform: String,
    profiles: Vec<(String, String)>,
    report: String,
    run: Run,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    id: String,
    repository: String,
    server_url: String,
    sha: String,
}

impl Inputs {
    #[inline]
    #[must_use]
    pub const fn new(
        platform: String,
        invocation_id: String,
        run: Run,
        dx_rc: Option<String>,
        report: String,
        changed_lines: String,
        profiles: Vec<(String, String)>,
    ) -> Self {
        Self {
            changed_lines,
            dx_rc,
            invocation_id,
            platform,
            profiles,
            report,
            run,
        }
    }
}

impl Run {
    #[inline]
    #[must_use]
    pub const fn new(sha: String, server_url: String, repository: String, run_id: String) -> Self {
        Self {
            repository,
            id: run_id,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    pub passed: bool,
    pub line: String,
    pub errors: Vec<String>,
}

#[inline]
pub fn gate(report: &str) -> Result<Gate, String> {
    let report = serde_json::from_str::<Value>(report)
        .map_err(|error| format!("the coverage report is not JSON: {error}"))?;
    let (Some(covered), Some(eligible), Some(status), Some(minimum)) = (
        report.get("covered_lines").and_then(Value::as_u64),
        report.get("eligible_lines").and_then(Value::as_u64),
        report.get("status").and_then(Value::as_str),
        report.get("minimum"),
    ) else {
        return Err("the coverage report lacks its status, minimum or line counts".to_owned());
    };
    let counts = format!(
        "coverage {covered}/{eligible} lines on {}",
        text(report.get("cell").unwrap_or(&Value::Null))
    );
    let errors = report
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_SOURCE_LINES)
        .map(|error| one_line(&text(error)))
        .collect();
    let (passed, line) = if minimum.is_null() {
        (
            true,
            format!("{counts}; MODULE.bazel sets no minimum coverage"),
        )
    } else if status == "pass" {
        (true, format!("{counts} meets minimum {minimum}%"))
    } else {
        (false, format!("{counts} misses minimum {minimum}%"))
    };
    Ok(Gate {
        passed,
        line: one_line(&line),
        errors,
    })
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
    let wall = profile["duration_micros"].as_i64()?;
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

#[inline]
#[must_use]
pub fn render(inputs: &Inputs) -> String {
    let cell = cell(&inputs.platform, &inputs.invocation_id);
    let dx_rc = inputs
        .dx_rc
        .as_deref()
        .map_or("unknown", str::trim_end)
        .to_owned();
    let gate = (!inputs.report.is_empty()).then(|| gate(&inputs.report));
    let changed_line = inputs
        .changed_lines
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(
            "not run (`dx.settings` in MODULE.bazel sets no `coverage_min_changed_lines`, or coverage stopped first)",
        );
    let missed = gate
        .as_ref()
        .is_some_and(|gate| gate.as_ref().map_or(true, |gate| !gate.passed));
    let status = if dx_rc == "0" && !missed {
        "PASS"
    } else {
        "FAIL"
    };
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
        run.sha, run.server_url, run.repository, run.id
    )
    .unwrap_or_default();
    match gate {
        Some(Ok(gate)) => {
            body.push_str(&gate.line);
            body.push_str("\n\n");
            fenced(&mut body, &gate.errors);
        }
        Some(Err(error)) => {
            body.push_str(&one_line(&error));
            body.push_str("\n\n");
        }
        None => {}
    }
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
        run.id
    )
    .unwrap_or_default();
    body.push_str("Scope: per-cell exact counts only; no cross-cell union, no averaged percentages, no rounding up. Codecov stays opt-in only, never required.\n\n");
    body.push_str("Findings outside the diff stay in counts only; no invented review locations.\n");
    body
}

#[cfg(test)]
mod lib_tests;
