use core::fmt::Display;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use chrono::Utc;
use dx_http::github::GitHub;
use dx_http::{Client, Settings};
use serde_json::Value;

mod evidence;
mod state;

const OWN_WORKFLOW: &str = ".github/workflows/switched-off.yml";

const USAGE: &str = "usage: off_state_bin PENDING_ISSUES OFF_JSON PLATFORMS_JSON PREBUILT_JSON WORKFLOW... -- LANG_JSON...";

fn main() -> ExitCode {
    let problems = run().unwrap_or_else(|error| vec![error]);
    for problem in &problems {
        drop(writeln!(io::stderr(), "dx-ci: {problem}"));
    }
    if problems.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn json(path: &str) -> Result<Value, String> {
    serde_json::from_str(&read(path)?).map_err(|error| format!("{path} is not valid: {error}"))
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
}

fn run() -> Result<Vec<String>, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut lists = args.split(|arg| arg == "--");
    let (Some([pending, off, platforms, prebuilt, workflows @ ..]), Some(manifests), None) =
        (lists.next(), lists.next(), lists.next())
    else {
        return Err(USAGE.to_owned());
    };
    if workflows.is_empty() || manifests.is_empty() {
        return Err(USAGE.to_owned());
    }
    let invalid = |path: &str, error: &dyn Display| format!("{path} is not valid: {error}");
    let pending: Vec<u64> =
        serde_json::from_str(&read(pending)?).map_err(|error| invalid(pending, &error))?;
    let listed: Vec<Value> =
        serde_json::from_str(&read(off)?).map_err(|error| invalid(off, &error))?;
    let workflows = workflows
        .iter()
        .map(|path| Ok((path.clone(), ci_workflow::parse(path, &read(path)?)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let manifests = manifests
        .iter()
        .map(|path| json(path))
        .collect::<Result<Vec<_>, String>>()?;
    let claims = evidence::claims(&manifests, &json(platforms)?)?;
    let unpublished = state::unpublished(&json(prebuilt)?)?;
    let pypi = Client::new(Settings::default()).map_err(|error| error.to_string())?;
    let token = env::var("GITHUB_TOKEN").ok();
    let github = GitHub::from_env(token, Path::new("."), Path::new("git"));
    let mut problems = state::problems(
        &github,
        &workflows,
        &listed,
        &pending,
        OWN_WORKFLOW,
        Utc::now(),
    )?;
    problems.extend(state::closed_issues(&github, unpublished)?);
    problems.extend(evidence::problems(&github, &pypi, evidence::PYPI, claims)?);
    Ok(problems)
}
