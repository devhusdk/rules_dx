use quality_commands::commands;
use quality_commands::launch::{LaunchError, ResolvedTool};
use quality_exec_schema::file_url;
use quality_plan_types::json_schema;

use super::split::{CheckInput, SplitCheck, required_config};
use super::{
    Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, execution, missing_base,
};
use core::slice;

const TAPLO_SCHEMAS_REL: &str = "dx-taplo-schemas/schemas.json";

pub(super) const MARKDOWN_CHECK_DEFAULT_KINDS: &str =
    include_str!("../../../configs/markdown_check/config.txt");

const PARSED: &[&str] = &[
    "asciidoctor",
    "biome",
    "djlint",
    "eslint",
    "gplint",
    "graphql_eslint",
    "prettier",
    "remark",
    "stylelint",
    "taplo",
    "tombi",
    "vale",
];

pub(super) fn parser(tool_id: &str, capability: &str) -> Option<&'static str> {
    match (tool_id, capability) {
        ("biome", "format") => Some("biome_format"),
        ("djlint", "format") => Some("djlint_format"),
        ("taplo", "format") => Some("taplo_format"),
        _ => PARSED.iter().copied().find(|id| *id == tool_id),
    }
}

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: true,
        id: "asciidoctor",
        invocation: Some(|input| Ok(commands::asciidoctor_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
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
            let config = eslint_config(input.tool, input.config)?;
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
                if input.capability == "typecheck" {
                    commands::graphql_typecheck(launch, input.refs, config, input.scratch_root)
                } else {
                    commands::graphql_eslint_check(launch, input.refs, config, input.scratch_root)
                }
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

pub(super) fn taplo_typecheck_invocations(
    input: &CheckInput<'_>,
    files: &[(String, Vec<u8>)],
) -> Result<Vec<(Vec<String>, Invocation)>, RunnerError> {
    let stand_ins = taplo_stand_ins("taplo", input.tool, input.scratch_root)?;
    let root_url = file_url(&input.scratch_root.to_string_lossy());
    let mut plain: Vec<(String, PathBuf)> = Vec::new();
    let mut pinned: Vec<(String, PathBuf, String)> = Vec::new();
    for file in files {
        let absolute = super::explicit_steps::staged_path(input.scratch_root, &file.0);
        let Some(url) = json_schema::remote_schema(&file.1) else {
            plain.push((file.0.clone(), absolute));
            continue;
        };
        if let Some(local) = stand_ins
            .as_ref()
            .and_then(|config| json_schema::stand_in_url(config, &url))
        {
            if !local
                .strip_prefix(&root_url)
                .is_some_and(|rest| rest.starts_with('/'))
            {
                return Err(execution(
                    "taplo",
                    format!(
                        "the stand-in for {url} is {local}, which is not under the scratch root {root_url}"
                    ),
                ));
            }
            pinned.push((file.0.clone(), absolute, local));
        }
    }
    let mut invocations = Vec::new();
    if !plain.is_empty() {
        let refs: Vec<&Path> = plain.iter().map(|file| file.1.as_path()).collect();
        let invocation = commands::taplo_typecheck(&input.tool.binary, &refs, input.config, None);
        invocations.push((
            plain.iter().map(|file| file.0.clone()).collect(),
            invocation,
        ));
    }
    for (name, path, schema) in &pinned {
        let invocation = commands::taplo_typecheck(
            &input.tool.binary,
            slice::from_ref(&path.as_path()),
            input.config,
            Some(schema),
        );
        invocations.push((vec![name.clone()], invocation));
    }
    Ok(invocations)
}

fn taplo_stand_ins(
    tool_id: &str,
    tool: &RealTool,
    root: &Path,
) -> Result<Option<json_schema::Config>, RunnerError> {
    let Some(entry) = tool
        .tool_files
        .iter()
        .find(|entry| entry.0 == TAPLO_SCHEMAS_REL)
    else {
        return Ok(None);
    };
    json_schema::parse_config(
        &super::explicit_steps::staged_path(root, &entry.0),
        &entry.1,
    )
    .map(Some)
    .map_err(|err| execution(tool_id, err))
}

pub(super) fn vale_check_invocation(
    tool: &RealTool,
    refs: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, RunnerError> {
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
) -> Invocation {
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
) -> Invocation {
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

pub(super) fn eslint_config<'path>(
    tool: &RealTool,
    config: Option<&'path Path>,
) -> Result<Option<&'path Path>, RunnerError> {
    let path = config.ok_or_else(|| missing_base("eslint"))?;
    let finds_it = matches!(
        tool.config_rel.as_deref(),
        Some("eslint.config.js" | "eslint.config.mjs" | "eslint.config.cjs")
    );
    Ok((!finds_it).then_some(path))
}

fn bound_config<'input>(
    tool_id: &str,
    input: &CheckInput<'input>,
) -> Result<&'input Path, RunnerError> {
    input.config.ok_or_else(|| missing_base(tool_id))
}

pub(super) fn tombi_report(scratch_root: &Path) -> PathBuf {
    scratch_root.join(quality_plan_types::TOMBI_REPORT_REL)
}
