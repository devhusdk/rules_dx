use crate::entry::{read_siblings, write_result};
use crate::session::{ParseSession, SessionInputs};
use alloc::collections::BTreeMap;
use core::cmp::Reverse;
use quality_exec_schema::schema::{self, Capture, ParsePlan, ParseStage};
use quality_plan_types::entry::{self, RunnerError};
use quality_plan_types::outcome::{self, FileInput};
use quality_request::entry::{groups, listed_resolves, unique, upstream_reports};
use quality_request::request::RealRequest;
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

fn read_reports(
    request: &RealRequest,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let sources = entry::read_sources(&request.sources)?;
    let parse_plan = report_plan(request)?;
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    let session = ParseSession::new(&parse_plan, shard.unwrap_or_default(), &scratch_parent);
    write_session(&session, &parse_plan, output, Some(&sources), |files| {
        session.run_upstream(files, request.unsafe_fixes)
    })
}

fn report_plan(request: &RealRequest) -> Result<ParsePlan, RunnerError> {
    let stages = request
        .stages
        .iter()
        .map(|stage| {
            let tool = request
                .tools
                .get(&stage.tool_id)
                .filter(|tool| !tool.upstream.is_empty())
                .ok_or_else(|| RunnerError::PipelineFailed {
                    detail: format!(
                        "{} {} needs a tool process, and this action only reads upstream diagnostics",
                        stage.tool_id, request.capability
                    ),
                })?;
            Ok(ParseStage {
                classes: stage.class_ids.clone(),
                config: tool.config_rel.clone(),
                files: stage.source_paths.clone(),
                tool: stage.tool_id.clone(),
                upstream: Some(upstream_reports(tool)),
                ..ParseStage::default()
            })
        })
        .collect::<Result<_, RunnerError>>()?;
    Ok(ParsePlan {
        capability: request.capability.clone(),
        producer: request.producer.clone(),
        resolves: unique(listed_resolves(request)?)?,
        siblings: unique(request.siblings.clone())?,
        sources: unique(request.sources.clone())?,
        stages,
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

fn ends_path(next: char) -> bool {
    next.is_whitespace() || matches!(next, '"' | '\'' | '`' | '<' | '>' | '|' | ':' | '*' | '?')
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
            } else if let Some(relative) = after.strip_prefix('/') {
                rest = relative;
            } else if let Some(relative) = after.strip_prefix('\\') {
                let end = relative.find(ends_path).unwrap_or(relative.len());
                let (path, following) = relative.split_at(end);
                kept.push_str(&path.replace('\\', "/"));
                rest = following;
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
    quality_worker::main_with("quality_parse", |args, _inputs| parse_args(args), args)
}

#[inline]
pub fn parse_args(args: &[String]) -> Result<(), String> {
    let captured = ["--capture", "--parse-plan"];
    for group in groups(args, &["--output", "--shard", captured[0], captured[1]])? {
        let output = group.flags.required("--output")?;
        let shard = group.flags.optional("--shard");
        if group.has_request() {
            if let Some(name) = captured
                .iter()
                .find(|name| group.flags.optional(name).is_some())
            {
                return Err(format!("{name} given with a request"));
            }
            read_reports(&group.request()?, output, shard)
        } else {
            let inputs = ParseInputs {
                capture: group.flags.required("--capture")?,
                parse_plan: group.flags.required("--parse-plan")?,
                scratch_parent: &env::temp_dir(),
            };
            parse_request(&inputs, output, shard, None)
        }
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "action_tests.rs"]
mod tests;
