use alloc::collections::BTreeSet;
use quality_commands::commands;
use quality_exec_schema::schema::Step;

use quality_preflight::terraform_preflight;

use super::explicit_steps::staged_path;
use super::split::{CheckInput, SplitCheck};
use super::staging::ZIZMOR_CONFIG_REL;
use super::{
    Path, PathBuf, RealBackend, RealTool, RunnerError, deadnix_reports, execution, lines_of,
    lychee_online, lychee_root, yamlfmt_document_start,
};

pub(super) const ZIZMOR_DEFAULTS: &str = include_str!("../../../configs/zizmor/config.txt");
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

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "ansible_lint",
        invocation: Some(|input| {
            let collections =
                RealBackend::ansible_collection_dirs("ansible_lint", input.staged, input.scratch)?;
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
                lychee_root(input.tool, input.scratch_root).as_deref(),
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
        invocation: Some(zizmor_check_invocation),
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
    bound_lines(tool_id, tool, config, TRIVY_DEFAULT_SEVERITIES)
}

fn bound_lines(
    tool_id: &str,
    tool: &RealTool,
    config: Option<&Path>,
    shipped: &str,
) -> Result<Vec<String>, RunnerError> {
    let Some(path) = config else {
        return Ok(lines_of(shipped));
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

pub(super) fn trivy_config_parsers(tool: &RealTool, steps: &[Step]) -> Vec<String> {
    let bicep = tool.path_tools.iter().any(|helper| helper.name == "bicep");
    let chart = helm_chart_root(tool).is_some();
    let scanner = tool
        .path_tools
        .iter()
        .find(|helper| helper.name == terraform_preflight::PATH_TOOL);
    steps
        .iter()
        .map(|step| {
            let preflight = scanner.is_some_and(|helper| {
                step.command
                    .argv
                    .first()
                    .is_some_and(|program| Path::new(program) == helper.binary)
            });
            if step.stdout_to.is_some() {
                "bicep_build"
            } else if bicep {
                "trivy_config_arm"
            } else if chart {
                "trivy_config_chart"
            } else if preflight {
                terraform_preflight::PATH_TOOL
            } else if step.if_ok {
                "trivy_config_terraform"
            } else {
                "trivy_config"
            }
            .to_owned()
        })
        .collect()
}

pub(super) fn preflight_binary<'tool>(
    tool_id: &str,
    tool: &'tool RealTool,
) -> Result<&'tool Path, RunnerError> {
    tool.path_tools
        .iter()
        .find(|helper| helper.name == terraform_preflight::PATH_TOOL)
        .map(|helper| helper.binary.as_path())
        .ok_or_else(|| {
            execution(
                tool_id,
                format!(
                    "{tool_id} needs the {} path tool",
                    terraform_preflight::PATH_TOOL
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
        mode.into(),
        root.as_os_str().to_owned(),
    ];
    argv.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    commands::Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

pub(super) fn yamlfmt_check_invocation(
    tool: &RealTool,
    refs: &[&Path],
    config: Option<&Path>,
) -> commands::Invocation {
    commands::yamlfmt_check(&tool.binary, refs, config, yamlfmt_document_start(tool))
}

fn zizmor_check_invocation(input: &CheckInput<'_>) -> Result<commands::Invocation, RunnerError> {
    let persona = bound_lines("zizmor", input.tool, input.config, ZIZMOR_DEFAULTS)?
        .into_iter()
        .next()
        .ok_or_else(|| execution("zizmor", "zizmor config names no persona".to_owned()))?;
    Ok(commands::zizmor_check(
        &input.tool.binary,
        input.refs,
        &staged_path(input.scratch_root, ZIZMOR_CONFIG_REL),
        &persona,
    ))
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
