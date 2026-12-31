use crate::FileInput;
use crate::entry::{self, SourcePaths};
use crate::max_rounds_for_capability;
use crate::real::{self, REAL_TOOLS, RealBackend, RealTool};
use alloc::collections::{BTreeMap, BTreeSet};
use quality_exec_schema::schema::{EXECROOT, ParsePlan, ParseStage, Plan, Stage};
use quality_plan_types::entry::{RunnerError, read_resolves, read_sources};
use quality_plan_types::outcome::StageSpec;
use quality_request::entry::{
    invocations, listed_dll_dirs, listed_files, listed_names, listed_resolves, listed_search_paths,
    read_tool_list, unique, upstream_reports,
};
use quality_request::request::{RealRequest, RequestTool};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const PATH_ENV: [&str; 2] = ["DX_BUF_BREAKING_AGAINST", "DX_CONFIG_PACKAGE"];

pub(crate) fn split_tool(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
) -> Result<RealTool, RunnerError> {
    let mut tool_files = Vec::new();
    if real::reads_tool_files(tool_id) {
        for (rel, exec) in tool_paths(tool_id, entry, sources)? {
            entry::stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
        }
    } else {
        for pair in &entry.files {
            if entry.config_rel.as_deref() == Some(pair.0.as_str())
                || real::also_reads(tool_id, &pair.0, &pair.1)
            {
                entry::stage_tool_file(tool_id, &pair.0, &pair.1, &mut tool_files)?;
            }
        }
    }
    Ok(RealTool {
        args: entry.args.clone(),
        binary: entry.binary.clone().unwrap_or_default(),
        config_rel: entry.config_rel.clone(),
        dialect: entry.dialect.clone(),
        dll_dirs: listed_dll_dirs(entry)
            .into_iter()
            .map(|dir| Path::new(EXECROOT).join(dir))
            .collect(),
        edition: entry.edition.clone(),
        extra_env: entry
            .env
            .iter()
            .map(|pair| {
                if PATH_ENV.contains(&pair.0.as_str()) {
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
        nested: false,
        path_tools: entry.path_tools.clone(),
        search_paths: listed_search_paths(entry)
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

fn stage_backend(
    request: &RealRequest,
    stage: &StageSpec,
    sources: &SourcePaths<'_>,
) -> Result<RealBackend, RunnerError> {
    let requested = requested_tool(request, stage)?;
    let entry = RequestTool {
        config_rel: stage.config.clone(),
        ..requested.clone()
    };
    let tool = RealTool {
        nested: stage.config != requested.config_rel,
        ..split_tool(&stage.tool_id, &entry, sources)?
    };
    let tools = BTreeMap::from([(stage.tool_id.clone(), tool)]);
    let scratch_parent = request
        .scratch_parent
        .as_ref()
        .map_or_else(env::temp_dir, PathBuf::from);
    Ok(RealBackend::new(tools, scratch_parent).with_unsafe_fixes(request.unsafe_fixes))
}

fn requested_tool<'request>(
    request: &'request RealRequest,
    stage: &StageSpec,
) -> Result<&'request RequestTool, RunnerError> {
    request
        .tools
        .get(&stage.tool_id)
        .ok_or_else(|| RunnerError::PipelineFailed {
            detail: format!("unknown tool: {}", stage.tool_id),
        })
}

pub(crate) fn tool_paths(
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
        for (rel, exec) in read_tool_list(tool_id, list)? {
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
        let files = dx_tool_sys::tree::files_as(&pair.0, Path::new(&pair.1)).map_err(|error| {
            RunnerError::UnreadableToolFile {
                detail: error.to_string(),
                rel: pair.0.clone(),
                tool: tool_id.to_owned(),
            }
        })?;
        out.extend(
            files
                .into_iter()
                .map(|(name, file)| (name, file.display().to_string())),
        );
    }
    Ok(out)
}

fn write_output(output: &str, text: &str) -> Result<(), RunnerError> {
    fs::write(output, text).map_err(|error| RunnerError::UnwritableOutput {
        detail: error.to_string(),
        output: output.to_owned(),
    })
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
    let (planned, parse_plan) = plan_shard(request, preread)?;
    write_output(outputs.parse_plan, &parse_plan.to_json())?;
    write_output(outputs.plan, &planned.to_json())
}

fn not_utf8_sources(
    request: &RealRequest,
    preread: Option<&[FileInput]>,
) -> Result<BTreeSet<String>, RunnerError> {
    let read;
    let files = if let Some(shared) = preread {
        shared
    } else {
        read = read_sources(&request.sources)?;
        &read
    };
    Ok(files
        .iter()
        .filter(|file| str::from_utf8(&file.bytes).is_err())
        .map(|file| file.path.clone())
        .collect())
}

#[inline]
pub fn plan_shard(
    request: &RealRequest,
    preread: Option<&[FileInput]>,
) -> Result<(Plan, ParsePlan), RunnerError> {
    let sources = SourcePaths::of(&request.sources);
    let backends = request
        .stages
        .iter()
        .map(|stage| stage_backend(request, stage, &sources))
        .collect::<Result<Vec<_>, _>>()?;
    let not_utf8 = not_utf8_sources(request, preread)?;
    let readable = |rel: &String| !not_utf8.contains(rel);
    let mut context_pairs = listed_resolves(request)?;
    let resolve_pairs = context_pairs.clone();
    let listed: Vec<String> = listed_files(request)?
        .into_iter()
        .map(|pair| pair.0)
        .collect();
    let resolves: Vec<String> = context_pairs.iter().map(|pair| pair.0.clone()).collect();
    context_pairs.extend(request.siblings.iter().cloned());
    context_pairs.extend(
        request
            .sources
            .iter()
            .filter(|pair| !readable(&pair.0))
            .cloned(),
    );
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
    for (stage, backend) in request.stages.iter().zip(&backends) {
        let tool = requested_tool(request, stage)?;
        let mut files = tool_paths(&stage.tool_id, tool, &sources)?;
        files.retain(|pair| readable(&pair.0));
        if real::reads_every_source(&stage.tool_id) {
            let tool_owned: BTreeSet<String> = files.iter().map(|pair| pair.0.clone()).collect();
            files.extend(
                request
                    .sources
                    .iter()
                    .filter(|pair| {
                        readable(&pair.0)
                            && !tool_owned.contains(&pair.0)
                            && !stage.source_paths.contains(&pair.0)
                    })
                    .cloned(),
            );
        }
        let mut source_paths = stage.source_paths.clone();
        source_paths.retain(readable);
        if source_paths.is_empty() {
            stages.push(Stage {
                tool: stage.tool_id.clone(),
                ..Stage::default()
            });
            continue;
        }
        let mut read = if !real::reads_sources(&stage.tool_id) {
            Vec::new()
        } else if let Some(shared) = preread {
            shared
                .iter()
                .filter(|file| source_paths.contains(&file.path))
                .cloned()
                .collect()
        } else {
            let wanted: Vec<(String, String)> = request
                .sources
                .iter()
                .filter(|pair| source_paths.contains(&pair.0))
                .cloned()
                .collect();
            read_sources(&wanted)?
        };
        if real::reads_resolves(&stage.tool_id) {
            read.extend(read_resolves(&resolve_pairs)?);
        }
        let mut planned = real::split_stage(
            backend,
            &stage.tool_id,
            &request.capability,
            source_paths,
            files,
            &real::Surroundings {
                check_only: &stage.check_only,
                context: &context,
                known: &known,
                listed: &listed,
                resolves: &resolves,
                siblings: &siblings,
                sources: &read,
            },
        )
        .map_err(|error| RunnerError::PipelineFailed {
            detail: stage.config.as_ref().map_or_else(
                || error.to_string(),
                |config| format!("{error} (config {config})"),
            ),
        })?;
        planned.placeholders.extend(
            listed_names(&stage.tool_id, tool)?
                .into_iter()
                .filter(|name| !known.contains(name)),
        );
        stages.push(planned);
    }
    let source_map = unique(request.sources.clone())?;
    let mut checked_sources = source_map.clone();
    checked_sources.retain(|rel, _| readable(rel));
    let parsers = request
        .stages
        .iter()
        .zip(&stages)
        .zip(&backends)
        .map(|((stage, planned), backend)| {
            real::step_parsers(
                backend,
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
        sources: source_map,
        stages: request
            .stages
            .iter()
            .zip(&stages)
            .zip(parsers)
            .map(
                |((stage, planned), (parsers, subject, delegated))| ParseStage {
                    classes: stage.class_ids.clone(),
                    config: planned.config.clone(),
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
        sources: checked_sources,
        stages,
    };
    Ok((planned, parse_plan))
}

#[inline]
#[must_use]
pub fn plan_cli(args: &[String]) -> i32 {
    quality_worker::main_with("quality_plan", |args, _inputs| plan_args(args), args)
}

fn rendered_chart_note(chart: &str, note: &str, output: &str) -> Result<(), String> {
    let read = |path: &str| fs::read(path).map_err(|error| format!("cannot read {path}: {error}"));
    let text = if real::is_library(&read(chart)?) {
        Vec::new()
    } else {
        read(note)?
    };
    fs::write(output, text).map_err(|error| format!("cannot write {output}: {error}"))
}

pub(crate) fn plan_args(args: &[String]) -> Result<(), String> {
    if let [mode, chart, note, output] = args
        && mode == "--rendered-chart-note"
    {
        return rendered_chart_note(chart, note, output);
    }
    for invocation in invocations(args, &["--output", "--parse-plan"], REAL_TOOLS)? {
        let outputs = PlanOutputs {
            parse_plan: invocation.flags.required("--parse-plan")?,
            plan: invocation.flags.required("--output")?,
        };
        plan_request(&invocation.request, None, &outputs).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "split_tests/mod.rs"]
mod tests;
