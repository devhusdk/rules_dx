use core::iter;

use super::explicit_steps::staged_path;
use super::split::{SplitCheck, required_config};
use super::{Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, commands, execution};
use quality_plan_types::{DART_OPTIONS_REL, DART_REPORT_REL};

const DART_CACHE_REL: &str = ".dx-dart-analysis";

const DART_SUMMARIES_REL: &str = ".dx-dart-summaries";

pub(super) struct DartSummaries<'tool> {
    pub analyzer: &'tool Path,
    pub listed: String,
    pub list_file: PathBuf,
    pub report: PathBuf,
}

pub(super) fn dart_summaries<'tool>(
    tool: &'tool RealTool,
    capability: &str,
    scratch_root: &Path,
) -> Result<Option<DartSummaries<'tool>>, RunnerError> {
    let Some(analyzer) = tool
        .args
        .first()
        .filter(|_| dart_reads_summaries(tool, capability))
    else {
        return Ok(None);
    };
    let Some((sdk, libraries)) = tool.search_paths.split_first() else {
        return Err(execution(
            "dart",
            "summary analysis has no SDK summary".to_owned(),
        ));
    };
    let mut listed = String::new();
    for (flag, path) in iter::once(("--sdk-summary", sdk))
        .chain(libraries.iter().map(|library| ("--summary", library)))
    {
        listed.push_str(flag);
        listed.push('\n');
        listed.push_str(&path.to_string_lossy());
        listed.push('\n');
    }
    Ok(Some(DartSummaries {
        analyzer: Path::new(analyzer),
        listed,
        list_file: staged_path(scratch_root, DART_SUMMARIES_REL),
        report: staged_path(scratch_root, DART_REPORT_REL),
    }))
}

fn dart_analysis(
    tool: &RealTool,
    summaries: Option<&DartSummaries<'_>>,
    scratch_root: &Path,
    files: &[&Path],
) -> Invocation {
    let options = staged_path(scratch_root, DART_OPTIONS_REL);
    match summaries {
        Some(summaries) => commands::dart_summary_analyze(
            summaries.analyzer,
            scratch_root,
            &summaries.list_file,
            &summaries.report,
            &options,
            files,
        ),
        None => commands::dart_analyze(
            &tool.binary,
            &staged_path(scratch_root, DART_CACHE_REL),
            &options,
            files,
        ),
    }
}

const PARSED: &[&str] = &[
    "chktex",
    "clang_format",
    "docstrfmt",
    "dscanner",
    "gersemi",
    "gofumpt",
    "julia_format",
    "latexindent",
    "mbake",
    "qmlformat",
    "staticcheck",
    "swift_format",
    "swift_lint",
    "swiftlint",
    "tinymist",
    "zig_ast_check",
    "zig_fmt",
];

pub(super) fn parser(tool_id: &str, tool: &RealTool, capability: &str) -> Option<&'static str> {
    match (tool_id, capability) {
        ("buildifier", _) => Some(buildifier_parser(capability)),
        ("dart", "format") => Some("dart_format"),
        ("dart", _) => Some(dart_parser(tool, capability)),
        _ => PARSED.iter().copied().find(|id| *id == tool_id),
    }
}

fn buildifier_parser(capability: &str) -> &'static str {
    if capability == "format" {
        "buildifier_format"
    } else {
        "buildifier"
    }
}

fn dart_parser(tool: &RealTool, capability: &str) -> &'static str {
    match (dart_reads_summaries(tool, capability), capability) {
        (true, "typecheck") => "dart_summaries_typecheck",
        (true, _) => "dart_summaries_lint",
        (false, "typecheck") => "dart_typecheck",
        (false, _) => "dart_lint",
    }
}

fn dart_reads_summaries(tool: &RealTool, capability: &str) -> bool {
    !tool.args.is_empty() && capability != "format"
}

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "dart",
        invocation: Some(|input| {
            if input.capability == "format" {
                return Ok(commands::dart_format_check(&input.tool.binary, input.refs));
            }
            let summaries = dart_summaries(input.tool, input.capability, input.scratch_root)?;
            Ok(dart_analysis(
                input.tool,
                summaries.as_ref(),
                input.scratch_root,
                input.refs,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "swift_format",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "swift_format",
                    "swift_format checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::swift_format_check(
                &input.tool.binary,
                file,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "latexindent",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "latexindent",
                    "latexindent checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::latexindent_check(
                &input.tool.binary,
                file,
                &RealBackend::latexindent_cruft(input.scratch_root),
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "buildifier",
        invocation: Some(|input| Ok(buildifier_check_invocation(input.tool, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "chktex",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "chktex",
                    "chktex checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::chktex_check(&input.tool.binary, file))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "clang_format",
        invocation: Some(|input| {
            Ok(commands::clang_format_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "docstrfmt",
        invocation: Some(|input| {
            Ok(commands::docstrfmt_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "docstrfmt")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "dscanner",
        invocation: Some(|input| {
            Ok(commands::dscanner_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "dscanner")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "gersemi",
        invocation: Some(|input| {
            Ok(commands::gersemi_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "gersemi")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "mbake",
        invocation: Some(|input| {
            Ok(commands::mbake_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "mbake")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "tinymist",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "tinymist",
                    "tinymist checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::tinymist_lint(
                &input.tool.binary,
                input.scratch_root,
                file,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "gofumpt",
        invocation: Some(|input| {
            Ok(commands::gofumpt_check(
                &input.tool.binary,
                input.refs,
                RealBackend::gofumpt_lang(input.tool)?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "julia_format",
        invocation: Some(|input| Ok(commands::julia_format_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "qmlformat",
        invocation: Some(|input| {
            Ok(commands::qmlformat_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "swift_lint",
        invocation: Some(|input| {
            Ok(commands::swift_lint(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "swiftlint",
        invocation: Some(|input| {
            Ok(commands::swiftlint(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "zig_ast_check",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "zig_ast_check",
                    "zig_ast_check checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::zig_ast_check(&input.tool.binary, file))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "zig_fmt",
        invocation: Some(|input| Ok(commands::zig_fmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "clang_tidy",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "staticcheck",
        invocation: None,
        per_file_on_failure: |_| false,
    },
];

pub(super) fn buildifier_check_invocation(tool: &RealTool, files: &[&Path]) -> Invocation {
    let cwd_rel = RealBackend::cwd_rel("buildifier", tool.config_rel.as_deref());
    commands::buildifier_check(
        &tool.binary,
        files,
        tool.config_rel.as_ref().map(|_| cwd_rel.as_str()),
    )
}

pub(super) fn qmllint_parser(capability: &str) -> &'static str {
    if capability == "typecheck" {
        "qmllint_typecheck"
    } else {
        "qmllint"
    }
}
