use crate::entry::{flag_groups, read_siblings, write_result};
use crate::session::{ParseSession, SessionInputs};
use alloc::collections::BTreeMap;
use core::cmp::Reverse;
use quality_exec_schema::schema::{self, Capture, ParsePlan};
use quality_plan_types::entry::{self, RunnerError};
use quality_plan_types::outcome::{self, FileInput};
use quality_result::proto::{Convergence, QualityResult};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn bad(detail: impl Into<String>) -> RunnerError {
    RunnerError::BadRequest {
        detail: detail.into(),
    }
}

fn read_input(path: &str) -> Result<Vec<u8>, RunnerError> {
    fs::read(path).map_err(|error| RunnerError::UnreadableRequest {
        detail: error.to_string(),
        path: path.to_owned(),
    })
}

fn pairs(mappings: &BTreeMap<String, String>) -> Vec<(String, String)> {
    mappings
        .iter()
        .map(|(workspace, exec)| (workspace.clone(), exec.clone()))
        .collect()
}

fn convergence(value: schema::Convergence) -> Result<Convergence, RunnerError> {
    match value.name() {
        "iteration_limit" => Ok(Convergence::IterationLimit),
        "oscillation" => Ok(Convergence::Oscillation),
        "stable" => Ok(Convergence::Stable),
        other => Err(bad(format!("unknown convergence {other}"))),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ParseInputs<'input> {
    pub capture: &'input str,
    pub parse_plan: &'input str,
    pub scratch_parent: &'input Path,
}

#[inline]
pub fn parse_request(
    inputs: &ParseInputs<'_>,
    output: &str,
    shard: Option<&str>,
    preread: Option<&[FileInput]>,
) -> Result<(), RunnerError> {
    let parse_plan = ParsePlan::from_json(&read_input(inputs.parse_plan)?)
        .map_err(|error| bad(error.to_string()))?;
    let capture =
        Capture::from_json(&read_input(inputs.capture)?).map_err(|error| bad(error.to_string()))?;
    let converged = (
        capture.changed,
        capture.rounds,
        convergence(capture.convergence)?,
    );
    let session = ParseSession::new(
        &parse_plan,
        shard.unwrap_or_default(),
        inputs.scratch_parent,
    );
    write_session(&session, &parse_plan, output, preread, |files| {
        session.run(files, converged, capture.runs)
    })
}

#[inline]
pub fn parse_upstream(
    parse_plan: &ParsePlan,
    scratch_parent: &Path,
    output: &str,
    shard: Option<&str>,
    sources: &[FileInput],
    unsafe_fixes: bool,
) -> Result<(), RunnerError> {
    let session = ParseSession::new(parse_plan, shard.unwrap_or_default(), scratch_parent);
    write_session(&session, parse_plan, output, Some(sources), |files| {
        session.run_upstream(files, unsafe_fixes)
    })
}

fn write_session(
    session: &ParseSession<'_>,
    parse_plan: &ParsePlan,
    output: &str,
    preread: Option<&[FileInput]>,
    run: impl FnOnce(SessionInputs<'_>) -> Result<QualityResult, outcome::RunnerError>,
) -> Result<(), RunnerError> {
    let owned;
    let files: &[FileInput] = if let Some(shared) = preread {
        shared
    } else {
        owned = entry::read_sources(&pairs(&parse_plan.sources))?;
        &owned
    };
    let siblings = read_siblings(&pairs(&parse_plan.siblings))?;
    let resolves = entry::read_resolves(&pairs(&parse_plan.resolves))?;
    let mut result =
        run((files, &siblings, &resolves)).map_err(|error| RunnerError::PipelineFailed {
            detail: error.to_string(),
        })?;
    strip_scratch_roots(&mut result, &session.scratch_roots());
    write_result(&result, output)
}

fn strip_scratch_roots(result: &mut QualityResult, roots: &[PathBuf]) {
    let mut names: Vec<String> = roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();
    names.sort_by_key(|name| Reverse(name.len()));
    let diagnostics = result
        .initial_diagnostics
        .iter_mut()
        .chain(result.terminal_diagnostics.iter_mut());
    for diagnostic in diagnostics {
        diagnostic.message = without_scratch_roots(&diagnostic.message, &names);
        for related in &mut diagnostic.related {
            related.message = without_scratch_roots(&related.message, &names);
        }
    }
}

fn without_scratch_roots(text: &str, roots: &[String]) -> String {
    let mut out = text.to_owned();
    for root in roots {
        let mut kept = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some((before, after)) = rest.split_once(root.as_str()) {
            kept.push_str(before);
            if after.starts_with(|next: char| next.is_ascii_alphanumeric() || next == '-') {
                kept.push_str(root);
                rest = after;
            } else if let Some(relative) = after.strip_prefix(['/', '\\']) {
                rest = relative;
            } else {
                kept.push('.');
                rest = after;
            }
        }
        kept.push_str(rest);
        out = kept;
    }
    out
}

#[inline]
#[must_use]
pub fn parse_cli(args: &[String]) -> i32 {
    quality_worker::main_with("quality_parse", parse_args, args)
}

#[inline]
pub fn parse_args(args: &[String]) -> Result<(), String> {
    let scratch_parent = env::temp_dir();
    for flags in flag_groups(args, &["--output", "--capture", "--parse-plan", "--shard"])? {
        let inputs = ParseInputs {
            capture: flags.required("--capture")?,
            parse_plan: flags.required("--parse-plan")?,
            scratch_parent: &scratch_parent,
        };
        parse_request(
            &inputs,
            flags.required("--output")?,
            flags.optional("--shard"),
            None,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}
