use alloc::collections::BTreeSet;
use quality_adapter::parsers::bicep::bicep_build_compile_error;
use quality_adapter::parsers::container_structure_test::parse_container_structure_test;
use quality_adapter::parsers::opa::parse_opa_check;
use quality_adapter::parsers::trivy_config::{Reported, parse_trivy_report, parse_trivy_source};
use quality_adapter::parsers::trivy_image_config::parse_trivy_image_config;
use quality_commands::commands;
use quality_finding::common::{FileFinding, ParseError, known_lexical};
use quality_finding::{ColumnEncoding, Finding, TextPosition, ToolSeverity};
use quality_manifest::arm_template::resource_list;
use quality_preflight::{regal_preflight, terraform_preflight};

use super::check::{ToolDef, group_by_parent};
use super::helm::rendered_message;
use super::split::SplitCheck;
use super::{
    Path, PathBuf, RealBackend, RealTool, RunnerError, Scratch, config_lines, deadnix_reports,
    dependency_failure, execution, lines_of, lychee_online, parse_child, parse_child_in, parsed,
    yamlfmt_document_start,
};

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "cue",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let cwd_rel = RealBackend::cwd_rel(call.tool_id, call.tool.config_rel.as_deref());
            if call.capability == "typecheck" {
                return backend.check_cue_vet(call.tool_id, call.tool, call.staged);
            }
            let invocation = commands::cue_check(&tool.binary, &refs);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let cwd = scratch.root().join(&cwd_rel);
            parse_child(tool_id, "cue", out, &strs, &cwd)
        },
    },
    ToolDef {
        id: "regal",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            let Some(config) = call.config else {
                return Err(execution(tool_id, "regal needs a config path".to_owned()));
            };
            let text = std::fs::read_to_string(config)
                .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
            regal_preflight::check_config(&text).map_err(|err| execution(tool_id, err))?;
            std::fs::create_dir_all(scratch.root().join(".regal"))
                .map_err(|err| execution(tool_id, format!("stage .regal: {err}")))?;
            let relative: Vec<&Path> = pairs
                .iter()
                .map(|pair| Path::new(pair.0.as_str()))
                .collect();
            let (_, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::regal_lint(&tool.binary, &relative, config);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, tool_id, out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "opa",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let capability = call.capability;
            let pairs = &call.staged.pairs;
            let resolve_pairs = &call.staged.resolve_pairs;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            if capability == "format" {
                let mut findings = Vec::new();
                for pair in pairs {
                    let (workspace, absolute) = (&pair.0, &pair.1);
                    let invocation = commands::opa_fmt_check(&tool.binary, absolute);
                    let out = backend.run(tool_id, tool, &invocation, scratch)?;
                    let input = std::fs::read(absolute)
                        .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
                    let file = absolute.to_string_lossy();
                    findings.extend(parse_child_in(
                        tool_id,
                        "opa",
                        out,
                        &quality_parse::Batch {
                            around: &[],
                            config: None,
                            cwd: scratch.root(),
                            names: &[file.as_ref()],
                            rels: &[workspace.as_str()],
                            staged: &[file.as_ref()],
                            texts: &[&input],
                        },
                    )?);
                }
                Ok(findings)
            } else {
                let mut all: Vec<&Path> = refs.clone();
                for pair in resolve_pairs {
                    let absolute = &pair.1;
                    if !all.contains(&absolute.as_path()) {
                        all.push(absolute.as_path());
                    }
                }
                let invocation = commands::opa_check(&tool.binary, &all);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                let owned_known: Vec<String> = all
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect();
                let known: Vec<&str> = owned_known.iter().map(String::as_str).collect();
                let mut findings = parsed(
                    tool_id,
                    parse_opa_check(&out.stdout, &out.stderr, out.code, &known),
                )?;
                let reported: Vec<String> = findings.iter().map(|item| item.file.clone()).collect();
                findings.retain(|found| strs.contains(&found.file.as_str()));
                if findings.is_empty() && !reported.is_empty() {
                    return Err(dependency_failure(
                        tool_id,
                        "opa check failed in dependencies before the owned files were type checked",
                        resolve_pairs,
                        &reported,
                    ));
                }
                Ok(findings)
            }
        },
    },
    ToolDef {
        id: "pkl",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            if call.capability == "typecheck" {
                return backend.check_pkl_eval(call.tool_id, call.tool, call.staged);
            }
            let invocation = commands::pkl_check(&tool.binary, &refs);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, "pkl", out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "modfmt",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::modfmt_check(&tool.binary, &refs);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, "modfmt", out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "tflint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            let Some(config) = call.config else {
                return Err(execution(tool_id, "tflint needs a config path".to_owned()));
            };
            let mut merged = Vec::new();
            for (dir, members) in group_by_parent(scratch.root(), pairs) {
                let names: Vec<&Path> = members
                    .iter()
                    .map(|member| Path::new(member.0.as_str()))
                    .collect();
                let invocation = commands::tflint_check(&tool.binary, &dir, &names, config);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                let staged: Vec<&str> = members.iter().map(|member| member.2.as_str()).collect();
                merged.extend(parse_child(tool_id, tool_id, out, &staged, scratch.root())?);
            }
            Ok(merged)
        },
    },
    ToolDef {
        id: "terraform",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let cwd_rel = RealBackend::cwd_rel(call.tool_id, call.tool.config_rel.as_deref());
            if call.capability == "typecheck" {
                return backend.check_terraform_validate(call.tool_id, call.tool, call.staged);
            }
            let invocation = commands::terraform_check(&tool.binary, &refs);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            let cwd = scratch.root().join(&cwd_rel);
            parse_child(tool_id, "terraform", out, &strs, &cwd)
        },
    },
    ToolDef {
        id: "yamlfmt",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = yamlfmt_check_invocation(tool, &refs, call.config);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, "yamlfmt", out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "shfmt",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::shfmt_check(&tool.binary, &refs);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, "shfmt", out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "psscriptanalyzer",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let capability = call.capability;
            let scratch = &call.staged.scratch;
            let config = call.config;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let (invocation, reads) = if capability == "format" {
                (
                    commands::psscriptanalyzer_format_check(&tool.binary, &refs, config),
                    "psscriptanalyzer_format",
                )
            } else {
                (
                    commands::psscriptanalyzer_check(&tool.binary, &refs, config),
                    "psscriptanalyzer",
                )
            };
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, reads, out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "trivy_config",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let cache = scratch.root().join("dx-trivy-cache");
            let owned_severities = trivy_severities(tool_id, tool, call.config)?;
            let severities: Vec<&str> = owned_severities.iter().map(String::as_str).collect();
            if let Some(chart_root) = helm_chart_root(tool) {
                return scan_chart(backend, call, &cache, &severities, &chart_root);
            }
            if let Some(bicep) = tool.path_tools.iter().find(|helper| helper.name == "bicep") {
                return scan_bicep(backend, call, &cache, &severities, &bicep.binary);
            }
            let mut findings = scan_terraform(backend, call, &cache, &severities)?;
            let (_, names) = super::single_run::paths(call);
            for name in &names {
                if terraform_preflight::is_terraform(Path::new(name)) {
                    continue;
                }
                let invocation = commands::trivy_config_check(
                    &tool.binary,
                    Path::new(name),
                    &cache,
                    &severities,
                );
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                findings.extend(parsed(
                    tool_id,
                    parse_trivy_source(&out.stdout, &out.stderr, out.code, name),
                )?);
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "trivy_image_config",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let cache = scratch.root().join("dx-trivy-cache");
            let Some(layout) = tool.args.first() else {
                return Err(execution(
                    tool_id,
                    "trivy_image_config needs the image layout path".to_owned(),
                ));
            };
            let source = Path::new(layout);
            if backend.replay.is_none() {
                let layout_dir = scratch.root().join(OCI_LAYOUT_DIR_REL);
                let from = std::env::current_dir()
                    .map_err(|err| execution(tool_id, format!("working directory: {err}")))?
                    .join(source);
                copy_layout(&from, &layout_dir)
                    .map_err(|err| execution(tool_id, format!("copy {}: {err}", from.display())))?;
                write_image_ignore(scratch.root())
                    .map_err(|err| execution(tool_id, format!("write ignore file: {err}")))?;
            }
            let (_, names) = super::single_run::paths(call);
            let Some(file) = names.first() else {
                return Ok(Vec::new());
            };
            let name = source
                .file_name()
                .map_or("image", |base| base.to_str().unwrap_or("image"));
            let relative = Path::new(OCI_LAYOUT_DIR_REL);
            let invocation = commands::trivy_image_config_check(&tool.binary, relative, &cache);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parsed(
                tool_id,
                parse_trivy_image_config(
                    &out.stdout,
                    &out.stderr,
                    out.code,
                    OCI_LAYOUT_DIR_REL,
                    name,
                    file,
                ),
            )
        },
    },
    ToolDef {
        id: "container_structure_test",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let Some((layout, configs)) = tool.args.split_first() else {
                return Err(execution(
                    tool_id,
                    "container_structure_test needs the image layout path".to_owned(),
                ));
            };
            if configs.is_empty() {
                return Ok(Vec::new());
            }
            let source = Path::new(layout);
            let archive = scratch.root().join(DOCKER_ARCHIVE_REL);
            let staged = structure_test_configs(scratch.root(), configs);
            if backend.replay.is_none() {
                let cwd = std::env::current_dir()
                    .map_err(|err| execution(tool_id, format!("working directory: {err}")))?;
                quality_exec_schema::oci::docker_archive(&cwd.join(source), &archive).map_err(
                    |err| execution(tool_id, format!("archive {}: {err}", source.display())),
                )?;
                for (config, target) in configs.iter().zip(&staged) {
                    let from = cwd.join(config);
                    let copied = target
                        .parent()
                        .map_or(Ok(()), std::fs::create_dir_all)
                        .and_then(|()| std::fs::copy(&from, target).map(|_bytes| ()));
                    copied.map_err(|err| {
                        execution(tool_id, format!("copy {}: {err}", from.display()))
                    })?;
                }
            }
            let (_, names) = super::single_run::paths(call);
            let Some(file) = names.first() else {
                return Ok(Vec::new());
            };
            let name = source
                .file_name()
                .map_or("image", |base| base.to_str().unwrap_or("image"));
            let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
            let invocation =
                commands::container_structure_test_check(&tool.binary, &archive, &refs);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parsed(
                tool_id,
                parse_container_structure_test(&out.stdout, &out.stderr, out.code, name, file),
            )
        },
    },
    ToolDef {
        id: "deadnix",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            if !tool.upstream_diagnostics.is_empty() {
                return RealBackend::check_file_family_delegated(tool_id, tool, pairs);
            }
            let (lambda_arg, lambda_pattern_names) = deadnix_reports(tool)?;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| {
                    Ok(commands::deadnix_check(
                        &tool.binary,
                        files,
                        lambda_arg,
                        lambda_pattern_names,
                    ))
                },
                |out, names| parse_child(tool_id, "deadnix", out.clone(), names, scratch.root()),
            )
        },
    },
    ToolDef {
        id: "nixfmt",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| Ok(commands::nixfmt_check(&tool.binary, files)),
                |out, names| parse_child(tool_id, "nixfmt", out.clone(), names, scratch.root()),
            )
        },
    },
    ToolDef {
        id: "topiary",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| Ok(commands::topiary_check(&tool.binary, files)),
                |out, names| parse_child(tool_id, "topiary", out.clone(), names, scratch.root()),
            )
        },
    },
    ToolDef {
        id: "ansible_lint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let config = call.config;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let collections = RealBackend::ansible_collection_dirs(tool_id, tool, scratch)?;
            let collection_refs: Vec<&Path> = collections.iter().map(PathBuf::as_path).collect();
            let context = commands::AnsibleLintContext {
                config,
                collections: &collection_refs,
                project_dir: scratch.root(),
            };
            let invocation = commands::ansible_lint_check(&tool.binary, &refs, &context);
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, "ansible_lint", out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "ast_grep",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            let rules = ast_grep_rules(call.config)?;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| Ok(commands::ast_grep_check(&tool.binary, files, rules)),
                |out, names| parse_child(tool_id, "ast_grep", out.clone(), names, scratch.root()),
            )
        },
    },
    ToolDef {
        id: "typos",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| Ok(commands::typos_check(&tool.binary, files, call.config)),
                |out, names| parse_child(tool_id, "typos", out.clone(), names, scratch.root()),
            )
        },
    },
    ToolDef {
        id: "zizmor",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let (refs, names) = super::single_run::paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = zizmor_check_invocation(tool, &refs, call.config)?;
            let out = backend.run(tool_id, tool, &invocation, scratch)?;
            parse_child(tool_id, "zizmor", out, &strs, scratch.root())
        },
    },
    ToolDef {
        id: "actionlint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| Ok(commands::actionlint_check(&tool.binary, files)),
                |out, names| parse_child(tool_id, "actionlint", out.clone(), names, scratch.root()),
            )
        },
    },
    ToolDef {
        id: "lychee",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            let root = scratch.root();
            let online = lychee_online(tool);
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| {
                    Ok(commands::lychee_check(
                        &tool.binary,
                        files,
                        root,
                        online,
                        call.config,
                    ))
                },
                |out, names| parse_child(tool_id, "lychee", out.clone(), names, root),
            )
        },
    },
    ToolDef {
        id: "keep_sorted",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let pairs = &call.staged.pairs;
            let scratch = &call.staged.scratch;
            if tool.upstream_diagnostics.is_empty() {
                backend.check_files(
                    tool_id,
                    tool,
                    scratch,
                    pairs,
                    |files| Ok(commands::keep_sorted_check(&tool.binary, files)),
                    |out, names| {
                        parse_child(tool_id, "keep_sorted", out.clone(), names, scratch.root())
                    },
                )
            } else {
                RealBackend::check_file_family_delegated(tool_id, tool, pairs)
            }
        },
    },
];

const ZIZMOR_DEFAULT_PERSONA: &str = include_str!("../../../configs/zizmor/config.txt");
const TRIVY_DEFAULT_SEVERITIES: &str = include_str!("../../../configs/trivy_config/config.txt");

pub(super) const ARM_DIR_REL: &str = "dx-bicep-arm";

pub(super) const DOCKER_ARCHIVE_REL: &str = "dx-oci-image.tar";

const PARSED: &[&str] = &[
    "actionlint",
    "ansible_lint",
    "ast_grep",
    "cue",
    "deadnix",
    "keep_sorted",
    "lychee",
    "modfmt",
    "nixfmt",
    "opa",
    "pkl",
    "psscriptanalyzer",
    "shfmt",
    "terraform",
    "topiary",
    "typos",
    "yamlfmt",
    "zizmor",
];

pub(super) fn parser(tool_id: &str, capability: &str) -> Option<&'static str> {
    match (tool_id, capability) {
        ("psscriptanalyzer", "format") => Some("psscriptanalyzer_format"),
        _ => PARSED.iter().copied().find(|id| *id == tool_id),
    }
}

pub(super) const OCI_LAYOUT_DIR_REL: &str = "dx-oci-layout";

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "ansible_lint",
        invocation: Some(|input| {
            let collections =
                RealBackend::ansible_collection_dirs("ansible_lint", input.tool, input.scratch)?;
            let collection_refs: Vec<&Path> = collections.iter().map(PathBuf::as_path).collect();
            let context = commands::AnsibleLintContext {
                config: input.config,
                collections: &collection_refs,
                project_dir: input.scratch_root,
            };
            Ok(commands::ansible_lint_check(
                &input.tool.binary,
                input.refs,
                &context,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "terraform",
        invocation: Some(|input| Ok(commands::terraform_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "cue",
        invocation: Some(|input| Ok(commands::cue_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "opa",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution("opa", "opa checks one file per spawn".to_owned()));
            };
            Ok(commands::opa_fmt_check(&input.tool.binary, file))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "psscriptanalyzer",
        invocation: Some(|input| {
            Ok(if input.capability == "format" {
                commands::psscriptanalyzer_format_check(
                    &input.tool.binary,
                    input.refs,
                    input.config,
                )
            } else {
                commands::psscriptanalyzer_check(&input.tool.binary, input.refs, input.config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "pkl",
        invocation: Some(|input| Ok(commands::pkl_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "actionlint",
        invocation: Some(|input| Ok(commands::actionlint_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "deadnix",
        invocation: Some(|input| {
            let (lambda_arg, lambda_pattern_names) = deadnix_reports(input.tool)?;
            Ok(commands::deadnix_check(
                &input.tool.binary,
                input.refs,
                lambda_arg,
                lambda_pattern_names,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "keep_sorted",
        invocation: Some(|input| Ok(commands::keep_sorted_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "lychee",
        invocation: Some(|input| {
            Ok(commands::lychee_check(
                &input.tool.binary,
                input.refs,
                input.scratch_root,
                lychee_online(input.tool),
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "nixfmt",
        invocation: Some(|input| Ok(commands::nixfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "modfmt",
        invocation: Some(|input| Ok(commands::modfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "shfmt",
        invocation: Some(|input| Ok(commands::shfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "topiary",
        invocation: Some(|input| Ok(commands::topiary_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ast_grep",
        invocation: Some(|input| {
            Ok(commands::ast_grep_check(
                &input.tool.binary,
                input.refs,
                ast_grep_rules(input.config)?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "typos",
        invocation: Some(|input| {
            Ok(commands::typos_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "yamlfmt",
        invocation: Some(|input| {
            Ok(yamlfmt_check_invocation(
                input.tool,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "zizmor",
        invocation: Some(|input| zizmor_check_invocation(input.tool, input.refs, input.config)),
        per_file_on_failure: |_| false,
    },
];

fn ast_grep_rules(config: Option<&Path>) -> Result<&Path, RunnerError> {
    config.ok_or_else(|| execution("ast_grep", "ast_grep needs a rule file".to_owned()))
}

pub(super) fn trivy_severities(
    tool_id: &str,
    tool: &RealTool,
    config: Option<&Path>,
) -> Result<Vec<String>, RunnerError> {
    let Some(path) = config else {
        return Ok(lines_of(TRIVY_DEFAULT_SEVERITIES));
    };
    let bytes = tool.bound_config().ok_or_else(|| {
        execution(
            tool_id,
            format!("read {}: it is not staged", path.display()),
        )
    })?;
    let text = str::from_utf8(bytes)
        .map_err(|err| execution(tool_id, format!("read {}: {err}", path.display())))?;
    Ok(lines_of(text))
}

pub(super) fn helm_chart_root(tool: &RealTool) -> Option<String> {
    let bytes = &tool
        .tool_files
        .iter()
        .find(|entry| entry.0 == "dx-helm/context.json")?
        .1;
    let doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    Some(doc.get("chart_root")?.as_str()?.to_owned())
}

fn scan_chart(
    backend: &RealBackend,
    call: &super::check::CheckCall<'_>,
    cache: &Path,
    severities: &[&str],
    chart_root: &str,
) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let scratch = &call.staged.scratch;
    let chart_abs = if chart_root.is_empty() {
        scratch.root().to_path_buf()
    } else {
        scratch
            .resolve(Path::new(chart_root))
            .map_err(|err| execution(tool_id, format!("chart root: {err}")))?
    };
    let staged: Vec<(String, &Path)> = call
        .staged
        .pairs
        .iter()
        .filter_map(|pair| {
            let rel = pair.1.strip_prefix(&chart_abs).ok()?;
            Some((rel.to_string_lossy().replace('\\', "/"), pair.1.as_path()))
        })
        .collect();
    let invocation = commands::trivy_config_check(&call.tool.binary, &chart_abs, cache, severities);
    let out = backend.run(tool_id, call.tool, &invocation, scratch)?;
    let report = parse_trivy_report(&out.stdout, &out.stderr, out.code);
    let mut findings: Vec<FileFinding> = parsed(tool_id, report)?
        .into_iter()
        .map(|entry| entry.found)
        .collect();
    let staged_as = |name: &str| staged.iter().find(|entry| entry.0 == name);
    for found in &mut findings {
        let target = found.file.replace('\\', "/");
        let mut place = staged_as(&target);
        if place.is_none() && target.starts_with("charts/") {
            found.finding.message = rendered_message(&target, &found.finding.message);
            place = staged_as("Chart.yaml");
        }
        let entry = parsed(
            tool_id,
            place.ok_or_else(|| ParseError::UnknownFile {
                path: found.file.clone(),
                tool: "trivy_config",
            }),
        )?;
        found.file = entry.1.to_string_lossy().into_owned();
        found.finding.start = TextPosition { line: 1, column: 1 };
        found.finding.end = None;
    }
    Ok(findings)
}

pub(super) struct TerraformScan {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
}

pub(super) fn terraform_scans(owned: &[PathBuf], around: &[PathBuf]) -> Vec<TerraformScan> {
    let terraform = |path: &&PathBuf| terraform_preflight::is_terraform(path);
    let dirs: BTreeSet<&Path> = owned
        .iter()
        .filter(terraform)
        .filter_map(|path| path.parent())
        .collect();
    let mut scans: Vec<TerraformScan> = Vec::new();
    for dir in dirs {
        if scans.iter().any(|scan| dir.starts_with(&scan.dir)) {
            continue;
        }
        let files: BTreeSet<&PathBuf> = owned
            .iter()
            .chain(around)
            .filter(terraform)
            .filter(|path| path.starts_with(dir))
            .collect();
        scans.push(TerraformScan {
            dir: dir.to_path_buf(),
            files: files.into_iter().cloned().collect(),
        });
    }
    scans
}

fn scan_terraform(
    backend: &RealBackend,
    call: &super::check::CheckCall<'_>,
    cache: &Path,
    severities: &[&str],
) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (_, owned) = super::single_run::paths(call);
    let owned_paths: Vec<PathBuf> = owned.iter().map(PathBuf::from).collect();
    let around: Vec<PathBuf> = call
        .staged
        .sibling_pairs
        .iter()
        .chain(&call.staged.resolve_pairs)
        .map(|pair| pair.1.clone())
        .collect();
    let around_names: Vec<String> = around
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let known: Vec<&str> = owned
        .iter()
        .chain(&around_names)
        .map(String::as_str)
        .collect();
    let mut findings: Vec<FileFinding> = Vec::new();
    for scan in terraform_scans(&owned_paths, &around) {
        let files: Vec<&Path> = scan.files.iter().map(PathBuf::as_path).collect();
        let first_owned = scan
            .files
            .iter()
            .find(|path| owned_paths.contains(path))
            .map_or_else(String::new, |path| path.to_string_lossy().into_owned());
        let mode = terraform_preflight::MODE_FILE;
        let problems = terraform_preflight_problems(backend, tool_id, tool, scratch, mode, &files)?;
        if !problems.is_empty() {
            findings.extend(module_source_findings(
                tool_id,
                scratch.root(),
                problems,
                &owned,
                &first_owned,
            ));
            continue;
        }
        let invocation = commands::trivy_config_check(&tool.binary, &scan.dir, cache, severities);
        let out = backend.run(tool_id, tool, &invocation, scratch)?;
        let staged_as = |file: &str| {
            let path = scan.dir.join(file);
            known_lexical("trivy_config", &known, &path.to_string_lossy())
        };
        let report = parse_trivy_report(&out.stdout, &out.stderr, out.code);
        for Reported { calls, mut found } in parsed(tool_id, report)? {
            if found.file.is_empty() {
                first_owned.clone_into(&mut found.file);
                let checked = scan.files.iter().filter(|path| owned_paths.contains(path));
                if checked.count() > 1 {
                    let shown = dx_path_core::posix(
                        scan.dir.strip_prefix(scratch.root()).unwrap_or(&scan.dir),
                    );
                    let place = if shown.is_empty() {
                        "the workspace root"
                    } else {
                        &shown
                    };
                    found.finding.message =
                        format!("{} (Trivy names no file in {place})", found.finding.message);
                }
                findings.push(found);
                continue;
            }
            if !terraform_preflight::is_terraform(Path::new(&found.file)) {
                continue;
            }
            let target = parsed(tool_id, staged_as(&found.file))?;
            if owned.iter().any(|name| name == target) {
                target.clone_into(&mut found.file);
            } else {
                let caller = calls.iter().rev().flatten().find_map(|at| {
                    let name = staged_as(&at.file).ok()?;
                    owned.iter().any(|own| own == name).then_some((name, at))
                });
                let Some((name, at)) = caller else {
                    for call in calls {
                        let _call = parsed(tool_id, call)?;
                    }
                    continue;
                };
                let shown = Path::new(target);
                found.finding.message = format!(
                    "{}:{}: {}",
                    dx_path_core::posix(shown.strip_prefix(scratch.root()).unwrap_or(shown)),
                    found.finding.start.line,
                    found.finding.message
                );
                found.finding.start = at.start;
                found.finding.end = at.end;
                name.clone_into(&mut found.file);
            }
            if !findings.contains(&found) {
                findings.push(found);
            }
        }
    }
    Ok(findings)
}

pub(super) fn terraform_preflight_problems(
    backend: &RealBackend,
    tool_id: &str,
    tool: &RealTool,
    scratch: &Scratch,
    mode: &str,
    paths: &[&Path],
) -> Result<Vec<(PathBuf, terraform_preflight::Problem)>, RunnerError> {
    let binary = preflight_binary(tool_id, tool)?;
    let invocation = preflight_invocation(binary, mode, scratch.root(), paths);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    match out.code {
        Some(0) => Ok(Vec::new()),
        Some(terraform_preflight::EXIT_PROBLEMS) => {
            let text = String::from_utf8_lossy(&out.stdout);
            terraform_preflight::parse_report(&text).map_err(|err| execution(tool_id, err))
        }
        code => Err(execution(
            tool_id,
            format!(
                "{} exited {code:?}: {}",
                terraform_preflight::SUBCOMMAND,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        )),
    }
}

pub(super) fn preflight_binary<'tool>(
    tool_id: &str,
    tool: &'tool RealTool,
) -> Result<&'tool Path, RunnerError> {
    tool.path_tools
        .iter()
        .find(|helper| helper.name == terraform_preflight::SUBCOMMAND)
        .map(|helper| helper.binary.as_path())
        .ok_or_else(|| {
            execution(
                tool_id,
                format!(
                    "{tool_id} needs the {} path tool",
                    terraform_preflight::SUBCOMMAND
                ),
            )
        })
}

pub(super) fn preflight_invocation(
    binary: &Path,
    mode: &str,
    root: &Path,
    paths: &[&Path],
) -> commands::Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        terraform_preflight::SUBCOMMAND.into(),
        mode.into(),
        root.as_os_str().to_owned(),
    ];
    argv.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    commands::Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

pub(super) fn module_source_findings(
    tool_id: &str,
    root: &Path,
    problems: Vec<(PathBuf, terraform_preflight::Problem)>,
    owned: &[String],
    fallback: &str,
) -> Vec<FileFinding> {
    problems
        .into_iter()
        .map(|(file, problem)| {
            if let Some(name) = owned.iter().find(|name| Path::new(name.as_str()) == file) {
                return module_source_finding(tool_id, name, problem);
            }
            let shown = dx_path_core::posix(file.strip_prefix(root).unwrap_or(&file));
            let message = format!("{shown}:{}: {}", problem.line, problem.message);
            module_source_finding(
                tool_id,
                fallback,
                terraform_preflight::Problem {
                    line: 1,
                    column: 1,
                    message,
                },
            )
        })
        .collect()
}

fn module_source_finding(
    tool_id: &str,
    name: &str,
    problem: terraform_preflight::Problem,
) -> FileFinding {
    FileFinding {
        file: name.to_owned(),
        finding: Finding {
            tool_id: tool_id.to_owned(),
            rule_id: terraform_preflight::RULE_MODULE_SOURCE.to_owned(),
            message: problem.message,
            severity: ToolSeverity::Error,
            start: TextPosition {
                line: problem.line,
                column: problem.column,
            },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

pub(super) fn yamlfmt_check_invocation(
    tool: &RealTool,
    refs: &[&Path],
    config: Option<&Path>,
) -> commands::Invocation {
    commands::yamlfmt_check(&tool.binary, refs, config, yamlfmt_document_start(tool))
}

pub(super) fn zizmor_check_invocation(
    tool: &RealTool,
    refs: &[&Path],
    config: Option<&Path>,
) -> Result<commands::Invocation, RunnerError> {
    let persona = config_lines("zizmor", config, ZIZMOR_DEFAULT_PERSONA)?
        .into_iter()
        .next()
        .ok_or_else(|| execution("zizmor", "zizmor config names no persona".to_owned()))?;
    Ok(commands::zizmor_check(&tool.binary, refs, &persona))
}

pub(super) fn structure_test_configs(root: &Path, configs: &[String]) -> Vec<PathBuf> {
    configs
        .iter()
        .enumerate()
        .map(|(index, config)| {
            let base = Path::new(config).file_name().unwrap_or_default();
            root.join("dx-structure-tests")
                .join(index.to_string())
                .join(base)
        })
        .collect()
}

fn write_image_ignore(scratch_root: &Path) -> Result<(), String> {
    use std::fs;
    fs::write(
        scratch_root.join(commands::TRIVY_IMAGE_IGNORE_REL),
        commands::TRIVY_IMAGE_IGNORE_BODY,
    )
    .map_err(|err| err.to_string())
}

fn copy_layout(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::fs;
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if fs::metadata(entry.path())?.is_dir() {
            copy_layout(&entry.path(), &target)?;
        } else {
            let _unused = fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn scan_bicep(
    backend: &RealBackend,
    call: &super::check::CheckCall<'_>,
    cache: &Path,
    severities: &[&str],
    bicep: &Path,
) -> Result<Vec<FileFinding>, RunnerError> {
    use std::fs;
    let tool_id = call.tool_id;
    let scratch = &call.staged.scratch;
    let arm_dir = scratch.root().join(ARM_DIR_REL);
    fs::create_dir_all(&arm_dir).map_err(|err| execution(tool_id, format!("arm dir: {err}")))?;
    let mut findings = Vec::new();
    for (index, pair) in call.staged.pairs.iter().enumerate() {
        let (workspace, absolute) = (&pair.0, &pair.1);
        let invocation = commands::bicep_build_stdout(bicep, absolute);
        let out = backend.run(tool_id, call.tool, &invocation, scratch)?;
        if out.code != Some(0i32) && bicep_build_compile_error(&out.stderr) {
            continue;
        }
        if out.code != Some(0i32) {
            return Err(execution(
                tool_id,
                format!(
                    "bicep build {workspace} failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            ));
        }
        let name = format!("{index}.json");
        let built = resource_list(&out.stdout)
            .map_err(|err| execution(tool_id, format!("ARM template of {workspace}: {err}")))?;
        let template = arm_dir.join(&name);
        fs::write(&template, built)
            .map_err(|err| execution(tool_id, format!("write {name}: {err}")))?;
        let scan = commands::trivy_config_check(&call.tool.binary, &template, cache, severities);
        let scanned = backend.run(tool_id, call.tool, &scan, scratch)?;
        let report = parse_trivy_source(&scanned.stdout, &scanned.stderr, scanned.code, &name);
        for mut found in parsed(tool_id, report)? {
            found.file = absolute.to_string_lossy().into_owned();
            found.finding.start = TextPosition { line: 1, column: 1 };
            found.finding.end = None;
            findings.push(found);
        }
    }
    Ok(findings)
}
