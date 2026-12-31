use quality_commands::commands;
use quality_commands::launch::{LaunchError, ResolvedTool};

use super::explicit_steps::staged_path;
use super::split::{CheckInput, SplitCheck, required_config};
use super::{
    Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, execution, missing_base,
};
use quality_exec_schema::schema::{SCRATCH, Stage, literal_glob};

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
                input.tool,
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
    tool: &RealTool,
    capability: &str,
    refs: &[&Path],
    config: Option<&Path>,
    scratch_root: &Path,
) -> Invocation {
    if capability == "format" {
        commands::taplo_format(&tool.binary, refs, config, true, &tool.nested_dir())
    } else {
        commands::taplo_lint(&tool.binary, refs, config, scratch_root, &tool.nested_dir())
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
        commands::biome_lint_check(&tool.binary, refs, config_dir, &tool.args)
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

pub(super) fn tombi_at_root(stage: &mut Stage) {
    let commands =
        stage
            .checks
            .iter_mut()
            .map(|step| &mut step.command)
            .chain(stage.fix.iter_mut().flat_map(|fix| {
                fix.groups
                    .iter_mut()
                    .map(|group| &mut group.command)
                    .chain(core::iter::once(&mut fix.command))
            }));
    let Some(config) = stage.config.as_deref() else {
        return;
    };
    let mut moved = false;
    for command in commands {
        let inside = Path::new(&command.cwd);
        let hidden = !command.cwd.is_empty()
            && stage
                .files
                .iter()
                .any(|file| literal_glob(file) != *file && !Path::new(file).starts_with(inside));
        if hidden {
            command.make_copies.push((
                format!("{SCRATCH}/{config}"),
                format!("{SCRATCH}/tombi.toml"),
            ));
            command.cwd.clear();
            moved = true;
        }
    }
    if moved {
        stage.config = Some("tombi.toml".to_owned());
    }
}

pub(super) fn tombi_report(scratch_root: &Path) -> PathBuf {
    staged_path(scratch_root, quality_plan_types::TOMBI_REPORT_REL)
}
