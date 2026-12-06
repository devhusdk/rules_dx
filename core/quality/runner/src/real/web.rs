use quality_adapter::commands;
use quality_adapter::json_schema::{self, Filetype, declared_schema};
use quality_adapter::launch::{LaunchError, ResolvedTool};
use quality_adapter::parsers::biome::{parse_biome_format, parse_biome_lint};
use quality_adapter::parsers::common::FileFinding;
use quality_adapter::parsers::djlint::{djlint_ran, parse_djlint, parse_djlint_format};
use quality_adapter::parsers::eslint::{parse_eslint, parse_graphql_eslint};
use quality_adapter::parsers::gplint::parse_gplint;
use quality_adapter::parsers::markdown::parse_markdown_findings;
use quality_adapter::parsers::prettier::parse_prettier_check_with_sources;
use quality_adapter::parsers::remark::parse_remark;
use quality_adapter::parsers::stylelint::parse_stylelint;
use quality_adapter::parsers::taplo::{
    parse_taplo_format_check, parse_taplo_lint, taplo_schema_offline,
};
use quality_adapter::parsers::tombi::parse_tombi;
use quality_adapter::parsers::vale::parse_vale;

use super::check::{CheckCall, ToolDef};
use super::split::{CheckInput, SplitCheck, required_config};
use super::{
    Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, TOMBI_REPORT_REL, execution,
    missing_base, parsed, reanchor,
};
use core::slice;
use std::fs;

const TAPLO_SCHEMAS_REL: &str = "dx-taplo-schemas/schemas.json";

pub(super) const MARKDOWN_CHECK_DEFAULT_KINDS: &str =
    include_str!("../../../configs/markdown_check/config.txt");

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "markdown_check",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let specs: Vec<(&str, &Path)> = pairs
                .iter()
                .map(|(workspace, absolute)| (workspace.as_str(), absolute.as_path()))
                .collect();
            let sibling_specs: Vec<(&str, &Path)> = call
                .staged
                .sibling_pairs
                .iter()
                .map(|(workspace, absolute)| (workspace.as_str(), absolute.as_path()))
                .collect();
            let kind_text = match call.config {
                Some(path) => fs::read_to_string(path)
                    .map_err(|err| execution(tool_id, format!("read {}: {err}", path.display())))?,
                None => MARKDOWN_CHECK_DEFAULT_KINDS.to_owned(),
            };
            let kinds: Vec<&str> = kind_text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .collect();
            let invocation = commands::markdown_check(&tool.binary, &specs, &sibling_specs, &kinds);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let workspaces: Vec<&str> = pairs
                .iter()
                .map(|(workspace, _)| workspace.as_str())
                .collect();
            let reported = parsed(
                tool_id,
                parse_markdown_findings(&out.stdout, out.code, &workspaces),
            )?;
            let mut rerooted = Vec::with_capacity(reported.len());
            for found in reported {
                rerooted.push(FileFinding {
                    file: reanchor(tool_id, pairs, &found.file)?
                        .to_string_lossy()
                        .into_owned(),
                    finding: found.finding,
                });
            }
            Ok(rerooted)
        },
    },
    ToolDef {
        id: "taplo",
        run: |backend, call| {
            if call.capability == "typecheck" {
                return taplo_typecheck(backend, call);
            }
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = call.config;
            let invocation = taplo_check_invocation(
                &tool.binary,
                call.capability,
                &refs,
                config,
                scratch.root(),
            );
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            if call.capability == "format" {
                let batch = parsed(
                    tool_id,
                    parse_taplo_format_check(&out.stderr, out.code, &strs),
                );
                if batch.is_ok() || refs.len() < 2 {
                    return batch;
                }
                let mut merged = Vec::new();
                for (name, path) in strs.iter().zip(refs.iter()) {
                    let single =
                        commands::taplo_format(&tool.binary, slice::from_ref(path), config, true);
                    let single_out = backend.run(tool_id, tool, &single, scratch)?;
                    merged.extend(parsed(
                        tool_id,
                        parse_taplo_format_check(&single_out.stderr, single_out.code, &[*name]),
                    )?);
                }
                Ok(merged)
            } else {
                parsed(tool_id, parse_taplo_lint(&out.stderr, out.code, &strs))
            }
        },
    },
    ToolDef {
        id: "tombi",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let refs: Vec<&Path> = call
                .staged
                .pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = refs
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let report = tombi_report(scratch.root());
            if let Some(dir) = report.parent() {
                fs::create_dir_all(dir).map_err(|err| {
                    execution(tool_id, format!("create {}: {err}", dir.display()))
                })?;
            }
            let cwd_rel = RealBackend::cwd_rel(tool_id, tool.config_rel.as_deref());
            let invocation = if call.capability == "format" {
                commands::tombi_format_check(&tool.binary, &refs, &report, &cwd_rel)
            } else {
                commands::tombi_lint(&tool.binary, &refs, &report, &cwd_rel)
            };
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let body = fs::read(&report).map_err(|err| {
                execution(
                    tool_id,
                    format!(
                        "no diagnostics file (exit {:?}): {err}: {}",
                        out.code,
                        String::from_utf8_lossy(&out.stderr).trim()
                    ),
                )
            })?;
            parsed(tool_id, parse_tombi(&body, &out.stderr, out.code, &strs))
        },
    },
    ToolDef {
        id: "vale",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = vale_check_invocation(tool, &refs, call.config)?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let stdout_empty = out.stdout.iter().all(u8::is_ascii_whitespace)
                || (out.stdout.trim_ascii() == b"{}"
                    && !out.stderr.iter().all(u8::is_ascii_whitespace));
            let report = if stdout_empty {
                &out.stderr
            } else {
                &out.stdout
            };
            parsed(tool_id, parse_vale(report, out.code, &strs))
        },
    },
    ToolDef {
        id: "biome",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let capability = call.capability;
            let config_dir = RealBackend::biome_config_dir(tool, scratch)?;
            let cwd_rel = RealBackend::cwd_rel(tool_id, tool.config_rel.as_deref());
            let invocation = biome_check_invocation(tool, capability, &refs, &config_dir);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let cwd = scratch.root().join(&cwd_rel);
            let spelled: Vec<(String, &Path)> = pairs
                .iter()
                .map(|(_, absolute)| {
                    let shown = absolute.strip_prefix(&cwd).unwrap_or(absolute);
                    (shown.to_string_lossy().into_owned(), absolute.as_path())
                })
                .collect();
            let names: Vec<&str> = spelled.iter().map(|(shown, _)| shown.as_str()).collect();
            let report = if capability == "format" {
                parse_biome_format(&out.stdout, out.code, &names)
            } else {
                parse_biome_lint(&out.stdout, out.code, &names)
            };
            let mut findings = parsed(tool_id, report)?;
            for found in &mut findings {
                let absolute = spelled
                    .iter()
                    .find(|(shown, _)| *shown == found.file)
                    .map(|(_, absolute)| *absolute)
                    .ok_or_else(|| super::RunnerError::UnplaceableFinding {
                        tool_id: tool_id.to_owned(),
                        detail: format!("finding names unstaged file: {}", found.file),
                    })?;
                found.file = absolute.to_string_lossy().into_owned();
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "eslint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = call.config;
            let launch = ResolvedTool::direct(tool_id, &tool.binary);
            let invocation = match config {
                Some(cfg) => commands::eslint_check(&launch, &refs, cfg)
                    .map_err(|err| execution(tool_id, err.to_string()))?,
                None => {
                    return Err(missing_base(tool_id));
                }
            };
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parsed(tool_id, parse_eslint(&out.stdout, out.code, &strs))
        },
    },
    ToolDef {
        id: "gplint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let config = call.config;
            let launch = ResolvedTool::direct(tool_id, &tool.binary);
            let Some(cfg) = config else {
                return Err(missing_base(tool_id));
            };
            let mut owned: Vec<(PathBuf, &PathBuf)> = Vec::with_capacity(pairs.len());
            for (workspace, absolute) in pairs {
                let real = fs::canonicalize(absolute)
                    .map_err(|err| execution(tool_id, format!("resolve {workspace}: {err}")))?;
                owned.push((dx_path::without_verbatim(&real), absolute));
            }
            let path_refs: Vec<&Path> = owned.iter().map(|(real, _)| real.as_path()).collect();
            let invocation = commands::gplint_check(&launch, &path_refs, cfg)
                .map_err(|err| execution(tool_id, err.to_string()))?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            if out.stdout.is_empty() {
                return Err(execution(
                    tool_id,
                    format!(
                        "gplint printed no report (exit {:?}): {}",
                        out.code,
                        String::from_utf8_lossy(&out.stderr).trim()
                    ),
                ));
            }
            let real_names: Vec<String> = owned
                .iter()
                .map(|(real, _)| real.to_string_lossy().into_owned())
                .collect();
            let real_strs: Vec<&str> = real_names.iter().map(String::as_str).collect();
            let mut findings = parsed(tool_id, parse_gplint(&out.stdout, out.code, &real_strs))?;
            for found in &mut findings {
                for ((real, _), (workspace, _)) in owned.iter().zip(pairs.iter()) {
                    found.finding.message = found
                        .finding
                        .message
                        .replace(real.to_string_lossy().as_ref(), workspace);
                }
                if let Some((_, absolute)) = owned
                    .iter()
                    .find(|(real, _)| real.to_string_lossy() == found.file.as_str())
                {
                    found.file = absolute.to_string_lossy().into_owned();
                }
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "stylelint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = call.config;
            let launch = ResolvedTool::direct(tool_id, &tool.binary);
            let Some(cfg) = config else {
                return Err(missing_base(tool_id));
            };
            let invocation = commands::stylelint_check(&launch, &refs, cfg)
                .map_err(|err| execution(tool_id, err.to_string()))?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let report = if out.stdout.is_empty() {
                &out.stderr
            } else {
                &out.stdout
            };
            parsed(tool_id, parse_stylelint(report, out.code, &strs))
        },
    },
    ToolDef {
        id: "graphql_eslint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = call.config;
            let launch = ResolvedTool::direct(tool_id, &tool.binary);
            let Some(cfg) = config else {
                return Err(missing_base(tool_id));
            };
            let invocation = if call.capability == "typecheck" {
                commands::graphql_typecheck(&launch, &refs, cfg, scratch.root())
            } else {
                commands::graphql_eslint_check(&launch, &refs, cfg, scratch.root())
            }
            .map_err(|err| execution(tool_id, err.to_string()))?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            if !matches!(out.code, Some(0i32 | 1i32)) {
                let code = out
                    .code
                    .map_or_else(|| "signal".to_owned(), |code| code.to_string());
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(execution(
                    tool_id,
                    format!("exit {code}: {}", stderr.trim()),
                ));
            }
            parsed(tool_id, parse_graphql_eslint(&out.stdout, out.code, &strs))
        },
    },
    ToolDef {
        id: "prettier",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let config = call.config;
            let launch = ResolvedTool::direct(tool_id, &tool.binary);
            let invocation = commands::prettier_check(&launch, &refs, config)
                .map_err(|err| execution(tool_id, err.to_string()))?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let workspaces: Vec<&str> = pairs
                .iter()
                .map(|(workspace, _)| workspace.as_str())
                .collect();
            let report = parse_prettier_check_with_sources(
                &out.stderr,
                out.code,
                &workspaces,
                |workspace| {
                    let (_, absolute) = pairs.iter().find(|(known, _)| known == workspace)?;
                    fs::read_to_string(absolute).ok()
                },
            );
            let mut findings = parsed(tool_id, report)?;
            for found in &mut findings {
                let absolute = reanchor(tool_id, pairs, &found.file)?;
                found.file = absolute.to_string_lossy().into_owned();
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "remark",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs
                .iter()
                .map(|(_, absolute)| absolute.as_path())
                .collect();
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = call.config;
            let launch = ResolvedTool::direct(tool_id, &tool.binary);
            let invocation = commands::remark_check(&launch, &refs, config)
                .map_err(|err| execution(tool_id, err.to_string()))?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parsed(
                tool_id,
                parse_remark(&out.stdout, &out.stderr, out.code, &strs),
            )
        },
    },
    ToolDef {
        id: "djlint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let names: Vec<String> = pairs
                .iter()
                .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = call.config;
            let capability = call.capability;
            if capability != "format" && !tool.upstream_diagnostics.is_empty() {
                return backend.check_file_family_delegated(tool_id, tool, pairs);
            }
            let mut findings = Vec::new();
            for name in &strs {
                let file = [Path::new(name)];
                let one = [*name];
                if capability == "format" {
                    let invocation = commands::djlint_format_check(&tool.binary, &file, config);
                    let out = backend.run(tool_id, tool, &invocation, scratch)?;
                    let report = djlint_ran(&out.stderr)
                        .and_then(|()| parse_djlint_format(&out.stdout, out.code, &one));
                    findings.extend(parsed(tool_id, report)?);
                } else {
                    let invocation = commands::djlint_check(&tool.binary, &file, config);
                    let out = backend.run(tool_id, tool, &invocation, scratch)?;
                    let report = djlint_ran(&out.stderr)
                        .and_then(|()| parse_djlint(&out.stdout, out.code, &one));
                    findings.extend(parsed(tool_id, report)?);
                }
            }
            Ok(findings)
        },
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "biome",
        invocation: Some(|input| {
            let config = required_config(input, "biome")?;
            let config_dir = config.parent().unwrap_or(input.scratch_root);
            Ok(biome_check_invocation(
                input.tool,
                input.capability,
                input.refs,
                config_dir,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "djlint",
        invocation: Some(|input| {
            let build = if input.capability == "format" {
                commands::djlint_format_check
            } else {
                commands::djlint_check
            };
            Ok(build(&input.tool.binary, input.refs, input.config))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "eslint",
        invocation: Some(|input| {
            let config = bound_config("eslint", input)?;
            launched("eslint", input, |launch| {
                commands::eslint_check(launch, input.refs, config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "gplint",
        invocation: Some(|input| {
            let config = bound_config("gplint", input)?;
            launched("gplint", input, |launch| {
                commands::gplint_check(launch, input.refs, config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "graphql_eslint",
        invocation: Some(|input| {
            let config = bound_config("graphql_eslint", input)?;
            launched("graphql_eslint", input, |launch| {
                commands::graphql_eslint_check(launch, input.refs, config, input.scratch_root)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "tombi",
        invocation: Some(|input| {
            let report = tombi_report(input.scratch_root);
            let cwd_rel = RealBackend::cwd_rel("tombi", input.tool.config_rel.as_deref());
            Ok(if input.capability == "format" {
                commands::tombi_format_check(&input.tool.binary, input.refs, &report, &cwd_rel)
            } else {
                commands::tombi_lint(&input.tool.binary, input.refs, &report, &cwd_rel)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "prettier",
        invocation: Some(|input| {
            launched("prettier", input, |launch| {
                commands::prettier_check(launch, input.refs, input.config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "remark",
        invocation: Some(|input| {
            launched("remark", input, |launch| {
                commands::remark_check(launch, input.refs, input.config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "stylelint",
        invocation: Some(|input| {
            let config = bound_config("stylelint", input)?;
            launched("stylelint", input, |launch| {
                commands::stylelint_check(launch, input.refs, config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "taplo",
        invocation: Some(|input| {
            Ok(taplo_check_invocation(
                &input.tool.binary,
                input.capability,
                input.refs,
                input.config,
                input.scratch_root,
            ))
        }),
        per_file_on_failure: |capability| capability == "format",
    },
    SplitCheck {
        each_file: false,
        id: "vale",
        invocation: Some(|input| vale_check_invocation(input.tool, input.refs, input.config)),
        per_file_on_failure: |_| false,
    },
];

fn remote_schema(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    remote_schema_of(&bytes)
}

fn remote_schema_of(bytes: &[u8]) -> Option<String> {
    declared_schema(bytes, Filetype::Toml)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

/// The taplo typecheck spawns for the staged files, in the order the full runner runs them: one for every file without a remote schema, then one per file whose remote schema has a local stand-in.
pub(super) fn taplo_typecheck_invocations(
    input: &CheckInput<'_>,
    files: &[(String, Vec<u8>)],
) -> Result<Vec<Invocation>, RunnerError> {
    let stand_ins = taplo_stand_ins("taplo", input.tool, input.scratch_root)?;
    let mut plain: Vec<PathBuf> = Vec::new();
    let mut pinned: Vec<(PathBuf, String)> = Vec::new();
    for file in files {
        let absolute = super::explicit_steps::staged_path(input.scratch_root, &file.0);
        let Some(url) = remote_schema_of(&file.1) else {
            plain.push(absolute);
            continue;
        };
        if let Some(local) = stand_ins
            .as_ref()
            .and_then(|config| json_schema::stand_in_url(config, &url))
        {
            // The plan swaps the scratch root for its token in the argv text, which only finds a root spelt as the URL spells it.
            if !local.contains(&*input.scratch_root.to_string_lossy()) {
                return Err(execution(
                    "taplo",
                    format!(
                        "the stand-in for {url} is {local}, which does not name the scratch root as a path"
                    ),
                ));
            }
            pinned.push((absolute, local));
        }
    }
    let mut invocations = Vec::new();
    if !plain.is_empty() {
        let refs: Vec<&Path> = plain.iter().map(PathBuf::as_path).collect();
        invocations.push(commands::taplo_typecheck(
            &input.tool.binary,
            &refs,
            input.config,
            None,
        ));
    }
    for pin in &pinned {
        invocations.push(commands::taplo_typecheck(
            &input.tool.binary,
            slice::from_ref(&pin.0.as_path()),
            input.config,
            Some(&pin.1),
        ));
    }
    Ok(invocations)
}

fn taplo_stand_ins(
    tool_id: &str,
    tool: &RealTool,
    root: &Path,
) -> Result<Option<json_schema::Config>, RunnerError> {
    let Some((rel, bytes)) = tool
        .tool_files
        .iter()
        .find(|entry| entry.0 == TAPLO_SCHEMAS_REL)
    else {
        return Ok(None);
    };
    json_schema::parse_config(&super::explicit_steps::staged_path(root, rel), bytes)
        .map(Some)
        .map_err(|err| execution(tool_id, err))
}

fn taplo_typecheck(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let stand_ins = taplo_stand_ins(tool_id, tool, scratch.root())?;
    let mut plain: Vec<&Path> = Vec::new();
    let mut pinned: Vec<(&Path, String)> = Vec::new();
    let mut findings = Vec::new();
    for (_, absolute) in &call.staged.pairs {
        let Some(url) = remote_schema(absolute) else {
            plain.push(absolute);
            continue;
        };
        match stand_ins
            .as_ref()
            .and_then(|config| json_schema::stand_in_url(config, &url))
        {
            Some(local) => pinned.push((absolute, local)),
            None => findings.push(taplo_schema_offline(&absolute.to_string_lossy(), &url)),
        }
    }
    let mut run = |files: &[&Path], schema: Option<&str>| -> Result<(), RunnerError> {
        let names: Vec<String> = files
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        let invocation = commands::taplo_typecheck(&tool.binary, files, call.config, schema);
        let out = backend.run(tool_id, tool, &invocation, scratch)?;
        findings.extend(parsed(
            tool_id,
            parse_taplo_lint(&out.stderr, out.code, &strs),
        )?);
        Ok(())
    };
    if !plain.is_empty() {
        run(&plain, None)?;
    }
    for (path, local) in &pinned {
        run(slice::from_ref(path), Some(local))?;
    }
    Ok(findings)
}

pub(super) fn vale_check_invocation(
    tool: &RealTool,
    refs: &[&Path],
    config: Option<&Path>,
) -> Result<commands::Invocation, RunnerError> {
    let ini = config.ok_or_else(|| missing_base("vale"))?;
    let cwd_rel = RealBackend::cwd_rel("vale", tool.config_rel.as_deref());
    Ok(commands::vale_check(&tool.binary, ini, refs, &cwd_rel))
}

pub(super) fn taplo_check_invocation(
    binary: &Path,
    capability: &str,
    refs: &[&Path],
    config: Option<&Path>,
    scratch_root: &Path,
) -> commands::Invocation {
    if capability == "format" {
        commands::taplo_format(binary, refs, config, true)
    } else {
        commands::taplo_lint(binary, refs, config, scratch_root)
    }
}

fn biome_check_invocation(
    tool: &RealTool,
    capability: &str,
    refs: &[&Path],
    config_dir: &Path,
) -> commands::Invocation {
    let mut invocation = if capability == "format" {
        commands::biome_format_check(&tool.binary, refs, config_dir)
    } else {
        commands::biome_lint_check(&tool.binary, refs, config_dir)
    };
    invocation.cwd_rel = RealBackend::cwd_rel("biome", tool.config_rel.as_deref());
    invocation
}

fn launched(
    tool_id: &str,
    input: &CheckInput<'_>,
    build: impl FnOnce(&ResolvedTool) -> Result<Invocation, LaunchError>,
) -> Result<Invocation, RunnerError> {
    build(&ResolvedTool::direct(tool_id, &input.tool.binary))
        .map_err(|err| execution(tool_id, err.to_string()))
}

fn bound_config<'input>(
    tool_id: &str,
    input: &CheckInput<'input>,
) -> Result<&'input Path, RunnerError> {
    input.config.ok_or_else(|| missing_base(tool_id))
}

pub(super) fn tombi_report(scratch_root: &Path) -> PathBuf {
    scratch_root.join(TOMBI_REPORT_REL)
}
