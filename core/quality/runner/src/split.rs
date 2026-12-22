use crate::FileInput;
use crate::entry::{self, RunnerError, SourcePaths};
use crate::real::{self, RealBackend, RealTool};
use crate::request::{RealRequest, RequestTool};
use crate::{Convergence, StageSpec, max_rounds_for_capability};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Reverse;
use quality_exec_schema::paths::directory_files;
use quality_exec_schema::schema::{
    self, Capture, EXECROOT, ParsePlan, ParseStage, Plan, Run, UpstreamReports,
};
use quality_result::proto::QualityResult;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn bad(detail: impl Into<String>) -> RunnerError {
    RunnerError::BadRequest {
        detail: detail.into(),
    }
}

fn split_tool(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
    parsing: bool,
) -> Result<RealTool, RunnerError> {
    let mut tool_files = Vec::new();
    if real::reads_tool_files(tool_id) {
        for (rel, exec) in tool_paths(tool_id, entry, sources)? {
            entry::stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
        }
    } else if let Some(rel) = entry.config_rel.as_deref()
        && let Some(bound) = entry.files.iter().find(|pair| pair.0 == rel)
    {
        entry::stage_tool_file(tool_id, rel, &bound.1, &mut tool_files)?;
    }
    if parsing {
        let mut staged: BTreeSet<String> = entry.files.iter().map(|pair| pair.0.clone()).collect();
        for (rel, _) in entry::dep_entries(tool_id, entry, sources, &mut staged)? {
            if !tool_files.iter().any(|pair| pair.0 == rel) {
                tool_files.push((rel, Vec::new()));
            }
        }
        if real::checks_staged_names(tool_id) {
            let named: BTreeSet<String> = tool_files.iter().map(|pair| pair.0.clone()).collect();
            for (rel, _) in tool_paths(tool_id, entry, sources)? {
                if !named.contains(&rel) {
                    tool_files.push((rel, Vec::new()));
                }
            }
        }
    }
    Ok(RealTool {
        args: entry.args.clone(),
        binary: entry.binary.clone().unwrap_or_default(),
        config_rel: entry.config_rel.clone(),
        dialect: entry.dialect.clone(),
        dll_dirs: entry::listed_dll_dirs(entry)
            .into_iter()
            .map(|dir| Path::new(EXECROOT).join(dir))
            .collect(),
        edition: entry.edition.clone(),
        extra_env: entry
            .env
            .iter()
            .map(|pair| {
                if tool_id == "buf" && pair.0 == "DX_BUF_BREAKING_AGAINST" {
                    (
                        pair.0.clone(),
                        Path::new(EXECROOT)
                            .join(&pair.1)
                            .to_string_lossy()
                            .into_owned(),
                    )
                } else {
                    pair.clone()
                }
            })
            .collect(),
        path_tools: entry.path_tools.clone(),
        search_paths: entry::listed_search_paths(entry)
            .into_iter()
            .map(|dir| {
                if real::plans_search_paths(tool_id) {
                    Path::new(EXECROOT).join(entry::site_packages(dir))
                } else {
                    dir
                }
            })
            .collect(),
        tool_files,
        upstream_diagnostics: entry.upstream.clone(),
    })
}

fn split_backend(request: &RealRequest, parsing: bool) -> Result<RealBackend, RunnerError> {
    let sources = SourcePaths::of(&request.sources);
    let mut tools = BTreeMap::new();
    for (tool_id, entry) in &request.tools {
        let _unused = tools.insert(
            tool_id.clone(),
            split_tool(tool_id, entry, &sources, parsing)?,
        );
    }
    let scratch_parent = request
        .scratch_parent
        .as_ref()
        .map_or_else(env::temp_dir, PathBuf::from);
    Ok(RealBackend::new(tools, scratch_parent).with_unsafe_fixes(request.unsafe_fixes))
}

fn tool_paths(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
) -> Result<Vec<(String, String)>, RunnerError> {
    let mut staged: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::with_capacity(entry.files.len());
    for pair in &entry.files {
        let _unused = staged.insert(pair.0.clone());
        out.push(pair.clone());
    }
    for list in &entry.file_lists {
        for (rel, exec) in entry::read_tool_list(tool_id, list)? {
            if !sources.has_rel(&rel) && staged.insert(rel.clone()) {
                out.push((rel, exec));
            }
        }
    }
    out.extend(entry::dep_entries(tool_id, entry, sources, &mut staged)?);
    if real::reads_staged_names(tool_id) {
        return named_files(tool_id, &out);
    }
    Ok(out)
}

fn named_files(
    tool_id: &str,
    pairs: &[(String, String)],
) -> Result<Vec<(String, String)>, RunnerError> {
    let mut out = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let (rel, exec) = (&pair.0, &pair.1);
        if Path::new(exec).is_dir() {
            let files = directory_files(rel, Path::new(exec)).map_err(|error| {
                RunnerError::UnreadableToolFile {
                    detail: error.to_string(),
                    rel: rel.clone(),
                    tool: tool_id.to_owned(),
                }
            })?;
            out.extend(
                files
                    .into_iter()
                    .map(|(child_rel, child)| (child_rel, child.display().to_string())),
            );
        } else {
            out.push((rel.clone(), exec.clone()));
        }
    }
    Ok(out)
}

fn unique(pairs: Vec<(String, String)>) -> Result<BTreeMap<String, String>, RunnerError> {
    let mut out = BTreeMap::new();
    for (workspace, exec) in pairs {
        if out.contains_key(&workspace) {
            return Err(RunnerError::PipelineFailed {
                detail: format!("duplicate file: {workspace}"),
            });
        }
        let _unused = out.insert(workspace, exec);
    }
    Ok(out)
}

fn write_output(output: &str, text: &str) -> Result<(), RunnerError> {
    dx_atomic_fs_core::write_scratch(Path::new(output), text.as_bytes()).map_err(|error| {
        RunnerError::UnwritableOutput {
            detail: error.to_string(),
            output: output.to_owned(),
        }
    })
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

fn upstream_reports(entry: &RequestTool) -> UpstreamReports {
    UpstreamReports {
        files: entry
            .files
            .iter()
            .filter(|pair| quality_parse::delegated::reads_file(&pair.0))
            .cloned()
            .collect(),
        reports: entry
            .upstream
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PlanOutputs<'output> {
    pub parse_plan: &'output str,
    pub plan: &'output str,
}

#[inline]
pub fn plan_request(
    request: &RealRequest,
    preread: Option<&[FileInput]>,
    outputs: &PlanOutputs<'_>,
) -> Result<(), RunnerError> {
    let backend = split_backend(request, false)?;
    let sources = SourcePaths::of(&request.sources);
    let mut context_pairs = entry::listed_resolves(request)?;
    let resolve_pairs = context_pairs.clone();
    let resolves: Vec<String> = context_pairs.iter().map(|pair| pair.0.clone()).collect();
    context_pairs.extend(request.siblings.iter().cloned());
    let context = unique(context_pairs)?;
    let resolve_map = unique(resolve_pairs.clone())?;
    let sibling_map = unique(request.siblings.clone())?;
    let siblings: Vec<String> = request.siblings.iter().map(|pair| pair.0.clone()).collect();
    let known: BTreeSet<String> = request
        .sources
        .iter()
        .map(|pair| pair.0.clone())
        .chain(context.keys().cloned())
        .collect();
    let mut stages = Vec::with_capacity(request.stages.len());
    for stage in &request.stages {
        let tool =
            request
                .tools
                .get(&stage.tool_id)
                .ok_or_else(|| RunnerError::PipelineFailed {
                    detail: format!("unknown tool: {}", stage.tool_id),
                })?;
        let files = tool_paths(&stage.tool_id, tool, &sources)?;
        let mut read = if !real::reads_sources(&stage.tool_id) {
            Vec::new()
        } else if let Some(shared) = preread {
            shared
                .iter()
                .filter(|file| stage.source_paths.contains(&file.path))
                .cloned()
                .collect()
        } else {
            let wanted: Vec<(String, String)> = request
                .sources
                .iter()
                .filter(|pair| stage.source_paths.contains(&pair.0))
                .cloned()
                .collect();
            entry::read_sources(&wanted)?
        };
        if real::reads_resolves(&stage.tool_id) {
            read.extend(entry::read_resolves(&resolve_pairs)?);
        }
        stages.push(
            real::split_stage(
                &backend,
                &stage.tool_id,
                &request.capability,
                stage.source_paths.clone(),
                files,
                &real::Surroundings {
                    known: &known,
                    resolves: &resolves,
                    siblings: &siblings,
                    sources: &read,
                },
            )
            .map_err(|error| RunnerError::PipelineFailed {
                detail: error.to_string(),
            })?,
        );
    }
    let source_map = unique(request.sources.clone())?;
    let parsers = request
        .stages
        .iter()
        .zip(&stages)
        .map(|(stage, planned)| {
            real::step_parsers(
                &backend,
                &stage.tool_id,
                &request.capability,
                &planned.checks,
            )
            .and_then(|parsers| {
                let tool = backend.tool(&stage.tool_id)?;
                let delegated = real::is_delegated(&stage.tool_id, &request.capability, tool)?;
                Ok((
                    parsers,
                    real::parse_subject(&stage.tool_id, tool),
                    delegated,
                ))
            })
            .map_err(|error| RunnerError::PipelineFailed {
                detail: error.to_string(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let parse_plan = ParsePlan {
        capability: request.capability.clone(),
        producer: request.producer.clone(),
        resolves: resolve_map,
        siblings: sibling_map,
        sources: source_map.clone(),
        stages: request
            .stages
            .iter()
            .zip(&stages)
            .zip(parsers)
            .map(
                |((stage, planned), (parsers, subject, delegated))| ParseStage {
                    classes: stage.class_ids.clone(),
                    config: request
                        .tools
                        .get(&stage.tool_id)
                        .and_then(|tool| tool.config_rel.clone()),
                    files: stage.source_paths.clone(),
                    parsers,
                    per_file_on_failure: planned.per_file_on_failure,
                    subject,
                    tool: stage.tool_id.clone(),
                    upstream: request
                        .tools
                        .get(&stage.tool_id)
                        .filter(|_| delegated)
                        .map(upstream_reports),
                },
            )
            .collect(),
    };
    let planned = Plan {
        context,
        max_rounds: max_rounds_for_capability(&request.capability),
        sources: source_map,
        stages,
    };
    write_output(outputs.parse_plan, &parse_plan.to_json())?;
    write_output(outputs.plan, &planned.to_json())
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
}

#[inline]
pub fn parse_request(
    request: &RealRequest,
    inputs: &ParseInputs<'_>,
    output: &str,
    shard: Option<&str>,
    preread: Option<&[FileInput]>,
) -> Result<(), RunnerError> {
    let parse_plan = ParsePlan::from_json(&read_input(inputs.parse_plan)?)
        .map_err(|error| bad(error.to_string()))?;
    let capture =
        Capture::from_json(&read_input(inputs.capture)?).map_err(|error| bad(error.to_string()))?;
    let owned;
    let files: &[FileInput] = if let Some(shared) = preread {
        shared
    } else {
        owned = entry::read_sources(&pairs(&parse_plan.sources))?;
        &owned
    };
    let siblings = entry::read_siblings(&pairs(&parse_plan.siblings))?;
    let resolves = entry::read_resolves(&pairs(&parse_plan.resolves))?;
    let stages: Vec<StageSpec> = parse_plan
        .stages
        .iter()
        .map(|stage| StageSpec {
            class_ids: stage.classes.clone(),
            source_paths: stage.files.clone(),
            tool_id: stage.tool.clone(),
        })
        .collect();
    let (parsed, replayed): (Vec<Run>, Vec<Run>) = capture.runs.into_iter().partition(|run| {
        usize::try_from(run.stage)
            .ok()
            .and_then(|stage| parse_plan.stages.get(stage))
            .is_some_and(|stage| !stage.parsers.is_empty())
    });
    let backend = split_backend(request, true)?
        .with_shard(shard.unwrap_or_default())
        .with_replay(replayed);
    let mut result = real::run_replayed_pipeline(
        &parse_plan.producer,
        &parse_plan.capability,
        &stages,
        (files, &siblings, &resolves),
        &backend,
        (
            capture.changed,
            capture.rounds,
            convergence(capture.convergence)?,
        ),
        real::ParsedRuns {
            stages: &parse_plan.stages,
            runs: parsed,
        },
    )
    .map_err(|error| RunnerError::PipelineFailed {
        detail: error.to_string(),
    })?;
    strip_scratch_roots(&mut result, &backend.scratch_roots());
    entry::write_result(&result, output)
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
pub fn plan_args(args: &[String]) -> Result<(), String> {
    for invocation in entry::invocations(args, &["--output", "--parse-plan"])? {
        let outputs = PlanOutputs {
            parse_plan: invocation.flag("--parse-plan")?,
            plan: invocation.flag("--output")?,
        };
        plan_request(&invocation.request, None, &outputs).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[inline]
pub fn parse_args(args: &[String]) -> Result<(), String> {
    for invocation in
        entry::invocations(args, &["--output", "--capture", "--parse-plan", "--shard"])?
    {
        let inputs = ParseInputs {
            capture: invocation.flag("--capture")?,
            parse_plan: invocation.flag("--parse-plan")?,
        };
        parse_request(
            &invocation.request,
            &inputs,
            invocation.flag("--output")?,
            invocation.flags.get("--shard").map(String::as_str),
            None,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "split_tests/mod.rs"]
mod tests;
