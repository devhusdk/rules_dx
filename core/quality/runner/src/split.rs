//! The plan and parse halves of a split quality shard.
//!
//! Plan turns a request into the exec plan without reading any source; parse turns the exec capture back into the result the whole runner would write.

use crate::FileInput;
use crate::entry::{self, RunnerError, SourcePaths};
use crate::real::{self, RealBackend, RealTool};
use crate::request::{RealRequest, RequestTool};
use crate::{Convergence, max_rounds_for_capability};
use alloc::collections::{BTreeMap, BTreeSet};
use quality_exec::schema::{self, Capture, EXECROOT, Plan};
use quality_result::proto::QualityResult;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The name prefix `quality_commands` gives a scratch root, followed by random alphanumerics.
const SCRATCH_PREFIX: &str = "dx-scratch-";

fn bad(detail: impl Into<String>) -> RunnerError {
    RunnerError::BadRequest {
        detail: detail.into(),
    }
}

/// A tool for planning or parsing; a parse reads only the names of the dependencies, which is all a replayed spawn's argv needs.
fn split_tool(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
    parsing: bool,
) -> Result<RealTool, RunnerError> {
    let mut tool_files = Vec::new();
    if real::reads_tool_files(tool_id) {
        // These tools read the tool files themselves, so plan and parse load the ones the full runner does.
        for (rel, exec) in tool_paths(tool_id, entry, sources)? {
            entry::stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
        }
    } else if parsing && !entry.upstream.is_empty() {
        for pair in &entry.files {
            entry::stage_tool_file(tool_id, &pair.0, &pair.1, &mut tool_files)?;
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
        // These tools check the staged names before they spawn, so the replay stages every name as an empty file.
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
        search_paths: entry
            .search_paths
            .iter()
            .map(|dir| {
                if real::reads_search_paths(tool_id) {
                    Path::new(EXECROOT).join(entry::site_packages(dir.clone()))
                } else {
                    dir.clone()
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
            entry::tool_directory_paths(rel, Path::new(exec), &mut out).map_err(|error| {
                RunnerError::UnreadableToolFile {
                    detail: error.to_string(),
                    rel: rel.clone(),
                    tool: tool_id.to_owned(),
                }
            })?;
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

/// Writes the exec plan for a request.
///
/// # Errors
///
/// Returns an error when the request cannot be read, names a tool without a split plan or the plan cannot be written.
#[inline]
pub fn plan(request_path: &str, output: &str) -> Result<(), RunnerError> {
    plan_request(&entry::read_request(request_path)?, None, output)
}

/// Plans a request already read; `preread` is its sources when the caller has them, so they are not read again.
fn plan_request(
    request: &RealRequest,
    preread: Option<&[FileInput]>,
    output: &str,
) -> Result<(), RunnerError> {
    let backend = split_backend(request, false)?;
    let sources = SourcePaths::of(&request.sources);
    let mut context_pairs = entry::listed_resolves(request)?;
    let resolve_pairs = context_pairs.clone();
    let resolves: Vec<String> = context_pairs.iter().map(|pair| pair.0.clone()).collect();
    context_pairs.extend(request.siblings.iter().cloned());
    let context = unique(context_pairs)?;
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
    let mut planned = Plan::default();
    planned.context = context;
    planned.max_rounds = max_rounds_for_capability(&request.capability);
    planned.sources = unique(request.sources.clone())?;
    planned.stages = stages;
    dx_atomic_fs::write_scratch(Path::new(output), planned.to_json().as_bytes()).map_err(|error| {
        RunnerError::UnwritableOutput {
            detail: error.to_string(),
            output: output.to_owned(),
        }
    })
}

fn convergence(value: schema::Convergence) -> Result<Convergence, RunnerError> {
    match value.name() {
        "iteration_limit" => Ok(Convergence::IterationLimit),
        "oscillation" => Ok(Convergence::Oscillation),
        "stable" => Ok(Convergence::Stable),
        other => Err(bad(format!("unknown convergence {other}"))),
    }
}

/// Writes the result for a request from the exec capture.
///
/// # Errors
///
/// Returns an error when an input cannot be read, the capture does not match the request's checks or the result cannot be written.
#[inline]
pub fn parse(
    request_path: &str,
    capture_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    parse_request(
        &entry::read_request(request_path)?,
        capture_path,
        output,
        shard,
        None,
    )
}

/// Parses a request already read; `preread` is its sources when the caller has them, so they are not read again.
fn parse_request(
    request: &RealRequest,
    capture_path: &str,
    output: &str,
    shard: Option<&str>,
    preread: Option<&[FileInput]>,
) -> Result<(), RunnerError> {
    let bytes = fs::read(capture_path).map_err(|error| RunnerError::UnreadableRequest {
        detail: error.to_string(),
        path: capture_path.to_owned(),
    })?;
    let capture = Capture::from_json(&bytes).map_err(|error| bad(error.to_string()))?;
    let owned;
    let files: &[FileInput] = if let Some(shared) = preread {
        shared
    } else {
        owned = entry::read_sources(&request.sources)?;
        &owned
    };
    let siblings = entry::read_siblings(&request.siblings)?;
    // The full runner stages the resolves beside the sources, and cue picks its module roots from them.
    let resolves = entry::read_resolves(&entry::listed_resolves(request)?)?;
    let backend = split_backend(request, true)?
        .with_shard(shard.unwrap_or_default())
        .with_replay(capture.runs);
    let mut result = real::run_replayed_pipeline(
        &request.producer,
        &request.capability,
        &request.stages,
        (files, &siblings, &resolves),
        &backend,
        (
            capture.changed,
            capture.rounds,
            convergence(capture.convergence)?,
        ),
    )
    .map_err(|error| RunnerError::PipelineFailed {
        detail: error.to_string(),
    })?;
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    strip_scratch_roots(&mut result, &scratch_parent);
    entry::write_result(&result, output)
}

/// Removes the parse's scratch roots from the messages tools printed, so a rerun in another scratch writes the same bytes.
fn strip_scratch_roots(result: &mut QualityResult, scratch_parent: &Path) {
    let mut parents = vec![scratch_parent.to_path_buf()];
    if let Ok(canonical) = scratch_parent.canonicalize()
        && canonical != scratch_parent
    {
        parents.push(canonical);
    }
    let prefixes: Vec<String> = parents
        .iter()
        .map(|parent| parent.join(SCRATCH_PREFIX).to_string_lossy().into_owned())
        .collect();
    let diagnostics = result
        .initial_diagnostics
        .iter_mut()
        .chain(result.terminal_diagnostics.iter_mut());
    for diagnostic in diagnostics {
        diagnostic.message = without_scratch_roots(&diagnostic.message, &prefixes);
        for related in &mut diagnostic.related {
            related.message = without_scratch_roots(&related.message, &prefixes);
        }
    }
}

/// Drops each `<prefix><random>` root and the separator after it; a bare root becomes `.`.
fn without_scratch_roots(text: &str, prefixes: &[String]) -> String {
    let mut out = text.to_owned();
    for prefix in prefixes {
        let mut kept = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some((before, after)) = rest.split_once(prefix.as_str()) {
            kept.push_str(before);
            let name = after
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .count();
            if name == 0 {
                kept.push_str(prefix);
                rest = after;
                continue;
            }
            let tail = after.get(name..).unwrap_or_default();
            if let Some(relative) = tail.strip_prefix(['/', '\\']) {
                rest = relative;
            } else {
                kept.push('.');
                rest = tail;
            }
        }
        kept.push_str(rest);
        out = kept;
    }
    out
}

fn flags(args: &[String], names: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        if !names.contains(&arg.as_str()) {
            return Err(format!("unknown argument {arg}"));
        }
        let value = remaining
            .next()
            .ok_or_else(|| format!("{arg} needs a value"))?;
        let _unused = out.insert(arg.clone(), value.clone());
    }
    Ok(out)
}

fn required<'flags>(
    flags: &'flags BTreeMap<String, String>,
    name: &str,
) -> Result<&'flags str, String> {
    flags
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| format!("missing {name}"))
}

/// Runs `plan --request REQUEST --output PLAN`.
///
/// # Errors
///
/// Returns the error text when the arguments are wrong or planning fails.
#[inline]
pub fn plan_args(args: &[String]) -> Result<(), String> {
    let named = flags(args, &["--request", "--output"])?;
    plan(
        required(&named, "--request")?,
        required(&named, "--output")?,
    )
    .map_err(|error| error.to_string())
}

/// Plans, executes and parses one request in this process, for a host that has no exec action of its own.
///
/// The exec step runs in the current directory, the way the standalone `quality_exec` does, and keeps its scratch directories under the request's `scratch_parent`.
///
/// # Errors
///
/// Returns an error when any of the three steps fails; an exec failure keeps exec's own message.
#[inline]
pub fn run_request(
    request_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let request = entry::read_request(request_path)?;
    // Read once and shared by the plan and the parse.
    let files = entry::read_sources(&request.sources)?;
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    let exec_root = env::current_dir()
        .map_err(|error| RunnerError::ExecFailed(format!("current dir: {error}")))?;
    let plan_path = format!("{output}.plan.json");
    let capture_path = format!("{output}.capture.json");
    let ran = plan_request(&request, Some(&files), &plan_path)
        .and_then(|()| {
            quality_exec::run_files(
                Path::new(&plan_path),
                Path::new(&capture_path),
                &exec_root,
                &scratch_parent,
            )
            .map_err(|error| RunnerError::ExecFailed(error.0))
        })
        .and_then(|()| parse_request(&request, &capture_path, output, shard, Some(&files)));
    drop(fs::remove_file(&plan_path));
    drop(fs::remove_file(&capture_path));
    ran
}

/// Runs `parse --request REQUEST --capture CAPTURE --output RESULT [--shard SHARD]`.
///
/// # Errors
///
/// Returns the error text when the arguments are wrong or parsing fails.
#[inline]
pub fn parse_args(args: &[String]) -> Result<(), String> {
    let named = flags(args, &["--request", "--capture", "--output", "--shard"])?;
    parse(
        required(&named, "--request")?,
        required(&named, "--capture")?,
        required(&named, "--output")?,
        named.get("--shard").map(String::as_str),
    )
    .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;
