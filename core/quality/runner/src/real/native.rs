use quality_adapter::parsers::buildifier::parse_buildifier;
use quality_adapter::parsers::dart_analyze::{DartAnalyzeView, parse_dart_analyze};
use quality_adapter::parsers::dart_format::parse_dart_format;
use quality_adapter::parsers::fortitude::parse_fortitude;
use quality_adapter::parsers::qmlformat::parse_qmlformat;
use quality_adapter::parsers::qmllint::{QmllintView, parse_qmllint};
use quality_adapter::parsers::swift_format::parse_swift_format;
use quality_adapter::parsers::zig_ast_check::parse_zig_ast_check;
use quality_adapter::zig_guard;
use quality_finding::common::FileFinding;
use quality_parsers_markup::chktex::parse_chktex;
use quality_parsers_markup::latexindent::parse_latexindent;
use quality_parsers_markup::tinymist::parse_tinymist;

use core::iter;

use super::check::{CheckCall, ToolDef, in_file};
use super::split::{SplitCheck, required_config};
use super::{
    Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, commands, execution,
    fortran_free_form, parse_child, parsed,
};

const DART_OPTIONS_REL: &str = "analysis_options.yaml";

const DART_CACHE_REL: &str = ".dx-dart-analysis";

const DART_SUMMARIES_REL: &str = ".dx-dart-summaries";

const DART_REPORT_REL: &str = ".dx-dart-report.json";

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
    let Some(analyzer) = tool.args.first().filter(|_| capability != "format") else {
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
        list_file: scratch_root.join(DART_SUMMARIES_REL),
        report: scratch_root.join(DART_REPORT_REL),
    }))
}

fn dart_analysis(
    tool: &RealTool,
    summaries: Option<&DartSummaries<'_>>,
    scratch_root: &Path,
    files: &[&Path],
) -> Invocation {
    let options = scratch_root.join(DART_OPTIONS_REL);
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
            &scratch_root.join(DART_CACHE_REL),
            &options,
            files,
        ),
    }
}

const PARSED: &[&str] = &[
    "clang_format",
    "docstrfmt",
    "dscanner",
    "gersemi",
    "gofumpt",
    "julia_format",
    "mbake",
    "staticcheck",
    "swift_lint",
    "zig_fmt",
];

pub(super) fn parser(tool_id: &str) -> Option<&'static str> {
    PARSED.iter().copied().find(|id| *id == tool_id)
}

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "buildifier",
        run: buildifier,
    },
    ToolDef {
        id: "clang_format",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::clang_format_check(&call.tool.binary, &refs, call.config);
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "clang_format",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "gofumpt",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let lang = RealBackend::gofumpt_lang(call.tool)?;
            let out = run(
                backend,
                call,
                &commands::gofumpt_check(&call.tool.binary, &refs, lang),
            )?;
            parse_child(
                call.tool_id,
                "gofumpt",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "clang_tidy",
        run: |_backend, call| {
            if call.tool.upstream_diagnostics.is_empty() {
                return Err(execution(
                    call.tool_id,
                    "clang_tidy requires upstream diagnostics from a declared delegated action: direct execution without the authoritative compilation context is rejected".to_owned(),
                ));
            }
            RealBackend::check_clang_tidy_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "staticcheck",
        run: |backend, call| {
            if !call.tool.upstream_diagnostics.is_empty() {
                return RealBackend::check_staticcheck_delegated(
                    call.tool_id,
                    call.tool,
                    &call.staged.pairs,
                );
            }
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let cwd_rel = RealBackend::cwd_rel(call.tool_id, call.tool.config_rel.as_deref());
            let invocation = commands::staticcheck_check(
                &call.tool.binary,
                &refs,
                call.tool.config_rel.as_ref().map(|_| cwd_rel.as_str()),
            );
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "staticcheck",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "qmlformat",
        run: qmlformat,
    },
    ToolDef {
        id: "qmllint",
        run: qmllint,
    },
    ToolDef {
        id: "fortitude",
        run: |backend, call| {
            let (refs, _) = paths(call);
            let free_form: Vec<&Path> = refs
                .iter()
                .copied()
                .filter(|path| fortran_free_form(path))
                .collect();
            if free_form.is_empty() {
                return Ok(Vec::new());
            }
            let config = RealBackend::config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
            let invocation =
                commands::fortitude_check(&call.tool.binary, &free_form, config.as_deref());
            let out = run(backend, call, &invocation)?;
            let free_strs: Vec<&str> = free_form.iter().filter_map(|item| item.to_str()).collect();
            parsed(
                call.tool_id,
                parse_fortitude(&out.stdout, out.code, &free_strs),
            )
        },
    },
    ToolDef {
        id: "dscanner",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let Some(config) =
                RealBackend::config_abs(call.tool_id, call.tool, &call.staged.scratch)?
            else {
                return Err(execution(
                    call.tool_id,
                    "dscanner needs a config path".to_owned(),
                ));
            };
            let invocation = commands::dscanner_check(&call.tool.binary, &refs, &config);
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "dscanner",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "tinymist",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut findings = Vec::new();
            for absolute in &refs {
                let invocation = commands::tinymist_lint(
                    &call.tool.binary,
                    call.staged.scratch.root(),
                    absolute,
                );
                let out = run(backend, call, &invocation)?;
                findings.extend(parsed(
                    call.tool_id,
                    parse_tinymist(&out.stdout, &out.stderr, out.code, &strs),
                )?);
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "swift_format",
        run: |backend, call| {
            let config = RealBackend::config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
            let mut findings = Vec::new();
            for pair in &call.staged.pairs {
                let workspace = &pair.0;
                let absolute = &pair.1;
                let invocation = commands::swift_format_check(
                    &call.tool.binary,
                    absolute.as_path(),
                    config.as_deref(),
                );
                let out = run(backend, call, &invocation)?;
                let input = std::fs::read(absolute)
                    .map_err(|err| execution(call.tool_id, format!("read {workspace}: {err}")))?;
                let name = absolute.to_string_lossy();
                findings.extend(parsed(
                    call.tool_id,
                    parse_swift_format(&out.stdout, &out.stderr, out.code, &input, &name),
                )?);
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "swift_lint",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = RealBackend::config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
            let out = run(
                backend,
                call,
                &commands::swift_lint(&call.tool.binary, &refs, config.as_deref()),
            )?;
            parse_child(
                call.tool_id,
                "swift_lint",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "dart",
        run: dart,
    },
    ToolDef {
        id: "julia_format",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::julia_format_check(&call.tool.binary, &refs);
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "julia_format",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "zig_ast_check",
        run: zig_ast_check,
    },
    ToolDef {
        id: "zig_fmt",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::zig_fmt_check(&call.tool.binary, &refs),
            )?;
            parse_child(
                call.tool_id,
                "zig_fmt",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "chktex",
        run: |backend, call| {
            per_file(
                backend,
                call,
                |path| commands::chktex_check(&call.tool.binary, path),
                |out, name| {
                    parsed(
                        call.tool_id,
                        parse_chktex(&out.stdout, &out.stderr, out.code, &[name]),
                    )
                },
            )
        },
    },
    ToolDef {
        id: "latexindent",
        run: |backend, call| {
            let cruft = RealBackend::latexindent_cruft(call.staged.scratch.root());
            per_file(
                backend,
                call,
                |path| commands::latexindent_check(&call.tool.binary, path, &cruft, call.config),
                |out, name| {
                    parsed(
                        call.tool_id,
                        parse_latexindent(&out.stdout, &out.stderr, out.code, &[name]),
                    )
                },
            )
        },
    },
    ToolDef {
        id: "gersemi",
        run: |backend, call| {
            let config = need_config(call)?;
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::gersemi_check(&call.tool.binary, &refs, config);
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "gersemi",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "docstrfmt",
        run: |backend, call| {
            let config = need_config(call)?;
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::docstrfmt_check(&call.tool.binary, &refs, config);
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "docstrfmt",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
    ToolDef {
        id: "mbake",
        run: |backend, call| {
            let config = need_config(call)?;
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let invocation = commands::mbake_check(&call.tool.binary, &refs, config);
            let out = run(backend, call, &invocation)?;
            parse_child(
                call.tool_id,
                "mbake",
                out,
                &strs,
                call.staged.scratch.root(),
            )
        },
    },
];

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

fn paths<'a>(call: &'a CheckCall<'a>) -> (Vec<&'a Path>, Vec<String>) {
    let refs = call
        .staged
        .pairs
        .iter()
        .map(|pair| pair.1.as_path())
        .collect();
    let names = call
        .staged
        .pairs
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect();
    (refs, names)
}

fn run(
    backend: &RealBackend,
    call: &CheckCall<'_>,
    invocation: &Invocation,
) -> Result<quality_commands::exec::ChildOutput, RunnerError> {
    backend.run(call.tool_id, call.tool, invocation, &call.staged.scratch)
}

fn need_config<'a>(call: &CheckCall<'a>) -> Result<&'a Path, RunnerError> {
    call.config.ok_or_else(|| {
        execution(
            call.tool_id,
            format!("{} needs a config path", call.tool_id),
        )
    })
}

fn per_file<B, P>(
    backend: &RealBackend,
    call: &CheckCall<'_>,
    build: B,
    parse: P,
) -> Result<Vec<FileFinding>, RunnerError>
where
    B: Fn(&Path) -> Invocation,
    P: Fn(&quality_commands::exec::ChildOutput, &str) -> Result<Vec<FileFinding>, RunnerError>,
{
    let (refs, names) = paths(call);
    let mut merged = Vec::new();
    for (name, path) in names.iter().zip(refs.iter()) {
        let out = run(backend, call, &build(path))?;
        merged.extend(parse(&out, name).map_err(|err| in_file(err, name))?);
    }
    Ok(merged)
}

fn zig_ast_check(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    use core::str;
    use std::fs;
    let mut findings = per_file(
        backend,
        call,
        |path| commands::zig_ast_check(&call.tool.binary, path),
        |out, name| {
            parsed(
                call.tool_id,
                parse_zig_ast_check(&out.stdout, &out.stderr, out.code, &[name]),
            )
        },
    )?;
    let (refs, names) = paths(call);
    for (name, path) in names.iter().zip(refs) {
        let bytes =
            fs::read(path).map_err(|err| execution(call.tool_id, format!("read {name}: {err}")))?;
        if let Ok(source) = str::from_utf8(&bytes) {
            findings.extend(zig_guard::zig_guard(name, source));
        }
    }
    Ok(findings)
}

pub(super) fn buildifier_check_invocation(tool: &RealTool, files: &[&Path]) -> Invocation {
    let cwd_rel = RealBackend::cwd_rel("buildifier", tool.config_rel.as_deref());
    commands::buildifier_check(
        &tool.binary,
        files,
        tool.config_rel.as_ref().map(|_| cwd_rel.as_str()),
    )
}

fn buildifier(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let tool = call.tool;
    let reported = backend.check_files(
        call.tool_id,
        tool,
        &call.staged.scratch,
        &call.staged.pairs,
        |files| Ok(buildifier_check_invocation(tool, files)),
        |out, names| {
            parsed(
                call.tool_id,
                parse_buildifier(&out.stdout, &out.stderr, names),
            )
        },
    )?;
    let mut kept = Vec::with_capacity(reported.len());
    for mut found in reported {
        let syntax = found.finding.severity == quality_finding::ToolSeverity::Error;
        if syntax {
            clamp_to_text(&mut found);
            kept.push(found);
        } else if (call.capability == "format") == found.finding.rule_id.is_empty() {
            kept.push(found);
        }
    }
    Ok(kept)
}
fn qmlformat(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    use std::fs;
    let mut findings = Vec::new();
    for pair in &call.staged.pairs {
        let workspace = &pair.0;
        let absolute = &pair.1;
        let invocation =
            commands::qmlformat_check(&call.tool.binary, &[absolute.as_path()], call.config);
        let out = run(backend, call, &invocation)?;
        let input = fs::read(absolute)
            .map_err(|err| execution(call.tool_id, format!("read {workspace}: {err}")))?;
        let stdout = if input.contains(&b'\r') {
            out.stdout.clone()
        } else {
            lf_only(&out.stdout)
        };
        let found = parsed(
            call.tool_id,
            parse_qmlformat(&stdout, out.code, &input, workspace),
        )?;
        for mut item in found {
            item.file = absolute.to_string_lossy().into_owned();
            findings.push(item);
        }
    }
    Ok(findings)
}

fn lf_only(bytes: &[u8]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(bytes.len());
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
            continue;
        }
        kept.push(*byte);
    }
    kept
}

fn qmllint(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let view = if call.capability == "typecheck" {
        QmllintView::Typecheck
    } else {
        QmllintView::Lint
    };
    let pairs = &call.staged.pairs;
    if !call.tool.upstream_diagnostics.is_empty() {
        return RealBackend::check_qmllint_delegated(call.tool_id, call.tool, pairs, view);
    }
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let roots = super::staging::qml_import_roots(call.tool_id, &call.staged.resolve_pairs)?;
    let root_refs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    if let Some(settings) = call.config {
        super::staging::place_qmllint_settings(call.tool_id, settings, pairs)?;
    }
    let invocation =
        commands::qmllint_check(&call.tool.binary, &refs, &root_refs, call.config.is_some());
    let out = run(backend, call, &invocation)?;
    parsed(
        call.tool_id,
        parse_qmllint(&out.stdout, out.code, &strs, view),
    )
}

fn dart(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    use std::fs;
    use std::path;
    let tool_id = call.tool_id;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    if call.capability == "format" {
        let out = run(
            backend,
            call,
            &commands::dart_format_check(&call.tool.binary, &refs),
        )?;
        return parsed(
            tool_id,
            parse_dart_format(&out.stdout, &out.stderr, out.code, &strs),
        );
    }
    let root = fs::canonicalize(call.staged.scratch.root())
        .map(|real| dx_path_core::without_verbatim(&real))
        .map_err(|err| execution(tool_id, format!("canonicalize scratch root: {err}")))?;
    let mut files: Vec<(String, PathBuf)> = Vec::with_capacity(call.staged.pairs.len());
    for pair in &call.staged.pairs {
        let workspace = &pair.0;
        let absolute = &pair.1;
        let file = fs::canonicalize(absolute)
            .map(|real| dx_path_core::without_verbatim(&real))
            .map_err(|err| execution(tool_id, format!("resolve {workspace}: {err}")))?;
        files.push((workspace.clone(), file));
    }
    let file_refs: Vec<&Path> = files.iter().map(|pair| pair.1.as_path()).collect();
    let file_names: Vec<String> = files
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect();
    let file_strs: Vec<&str> = file_names.iter().map(String::as_str).collect();
    let options = root.join(DART_OPTIONS_REL);
    let summaries = dart_summaries(call.tool, call.capability, &root)?;
    if let Some(summaries) = summaries.as_ref() {
        fs::write(&summaries.list_file, &summaries.listed)
            .map_err(|err| execution(tool_id, format!("write the summary list: {err}")))?;
    }
    let invocation = dart_analysis(call.tool, summaries.as_ref(), &root, &file_refs);
    let out = run(backend, call, &invocation)?;
    let report = match summaries.as_ref() {
        Some(summaries) => fs::read(&summaries.report).map_err(|err| {
            execution(
                tool_id,
                format!(
                    "no diagnostics file (exit {:?}): {err}: {}",
                    out.code,
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            )
        })?,
        None => out.stdout,
    };
    let view = if call.capability == "typecheck" {
        DartAnalyzeView::Typecheck
    } else {
        DartAnalyzeView::Lint
    };
    let found = parsed(
        tool_id,
        parse_dart_analyze(
            &report,
            out.code,
            &file_strs,
            &options.to_string_lossy(),
            view,
        ),
    )?;
    let scratch_prefix = format!("{}{}", root.display(), path::MAIN_SEPARATOR);
    let mut owned = Vec::with_capacity(found.len());
    for mut item in found {
        if let Some(name) = file_names
            .iter()
            .position(|name| *name == item.file)
            .and_then(|at| names.get(at))
        {
            item.file.clone_from(name);
        }
        item.finding.message = item.finding.message.replace(&scratch_prefix, "");
        owned.push(item);
    }
    Ok(owned)
}

fn clamp_to_text(found: &mut FileFinding) {
    use std::fs;
    let Ok(text) = fs::read_to_string(&found.file) else {
        return;
    };
    let start = found.finding.start;
    let encoding = found.finding.encoding;
    if quality_adapter::line_col_to_byte(&text, start.line, start.column, encoding).is_some() {
        return;
    }
    let lines = u64::try_from(text.split_inclusive('\n').count().max(1)).unwrap_or(u64::MAX);
    let last = text.split_inclusive('\n').next_back().unwrap_or("");
    let body = last.strip_suffix('\n').unwrap_or(last);
    found.finding.start = quality_finding::TextPosition {
        line: lines,
        column: quality_adapter::column_width(body, encoding) + 1,
    };
}

#[cfg(test)]
#[path = "native_clamp_tests.rs"]
mod clamp_tests;
