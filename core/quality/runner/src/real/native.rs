use quality_adapter::parsers::buildifier::parse_buildifier;
use quality_adapter::parsers::chktex::parse_chktex;
use quality_adapter::parsers::clang_format::parse_clang_format;
use quality_adapter::parsers::common::FileFinding;
use quality_adapter::parsers::dart_analyze::{DartAnalyzeView, parse_dart_analyze};
use quality_adapter::parsers::dart_format::parse_dart_format;
use quality_adapter::parsers::docstrfmt::parse_docstrfmt;
use quality_adapter::parsers::dfmt::parse_dfmt;
use quality_adapter::parsers::dscanner::parse_dscanner;
use quality_adapter::parsers::fortitude::parse_fortitude;
use quality_adapter::parsers::gersemi::parse_gersemi;
use quality_adapter::parsers::gofumpt::parse_gofumpt;
use quality_adapter::parsers::julia_format::parse_julia_format;
use quality_adapter::parsers::latexindent::parse_latexindent;
use quality_adapter::parsers::mbake::parse_mbake;
use quality_adapter::parsers::qmlformat::parse_qmlformat;
use quality_adapter::parsers::qmllint::{QmllintView, parse_qmllint};
use quality_adapter::parsers::staticcheck::parse_staticcheck;
use quality_adapter::parsers::swift_format::parse_swift_format;
use quality_adapter::parsers::swift_lint::parse_swift_lint;
use quality_adapter::parsers::swiftlint::parse_swiftlint;
use quality_adapter::parsers::tinymist::parse_tinymist;
use quality_adapter::parsers::zig_ast_check::parse_zig_ast_check;
use quality_adapter::parsers::zig_fmt::parse_zig_fmt;
use quality_adapter::zig_guard;

use super::check::{CheckCall, ToolDef, in_file};
use super::split::{SplitCheck, required_config};
use super::{
    Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, commands, execution,
    fortran_free_form, hint_dir, parsed,
};

const DART_OPTIONS_REL: &str = "analysis_options.yaml";

const DART_CACHE_REL: &str = ".dx-dart-analysis";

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
            parsed(
                call.tool_id,
                parse_clang_format(&out.stderr, out.code, &strs),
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
            parsed(call.tool_id, parse_gofumpt(&out.stdout, out.code, &strs))
        },
    },
    ToolDef {
        id: "clang_tidy",
        run: |backend, call| {
            if call.tool.upstream_diagnostics.is_empty() {
                return Err(execution(
                    call.tool_id,
                    "clang_tidy requires upstream diagnostics from a declared delegated action: direct execution without the authoritative compilation context is rejected".to_owned(),
                ));
            }
            backend.check_clang_tidy_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "staticcheck",
        run: |backend, call| {
            if !call.tool.upstream_diagnostics.is_empty() {
                return backend.check_staticcheck_delegated(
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
                hint_dir(call.tool.config_rel.as_deref(), &cwd_rel),
            );
            let out = run(backend, call, &invocation)?;
            parsed(
                call.tool_id,
                parse_staticcheck(&out.stdout, out.code, &strs),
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
            let config = backend.config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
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
            let Some(config) = backend.config_abs(call.tool_id, call.tool, &call.staged.scratch)?
            else {
                return Err(execution(
                    call.tool_id,
                    "dscanner needs a config path".to_owned(),
                ));
            };
            let invocation = commands::dscanner_check(&call.tool.binary, &refs, &config);
            let out = run(backend, call, &invocation)?;
            parsed(call.tool_id, parse_dscanner(&out.stdout, out.code, &strs))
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
            let config = backend.config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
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
            let config = backend.config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
            let out = run(
                backend,
                call,
                &commands::swift_lint(&call.tool.binary, &refs, config.as_deref()),
            )?;
            parsed(
                call.tool_id,
                parse_swift_lint(&out.stdout, &out.stderr, out.code, &strs),
            )
        },
    },
    ToolDef {
        id: "swiftlint",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let config = backend.config_abs(call.tool_id, call.tool, &call.staged.scratch)?;
            let out = run(
                backend,
                call,
                &commands::swiftlint(&call.tool.binary, &refs, config.as_deref()),
            )?;
            parsed(
                call.tool_id,
                parse_swiftlint(&out.stdout, &out.stderr, out.code, &strs),
            )
        },
    },
    ToolDef {
        id: "dfmt",
        run: |backend, call| {
            let mut findings = Vec::new();
            for pair in &call.staged.pairs {
                let workspace = &pair.0;
                let absolute = &pair.1;
                let out = run(
                    backend,
                    call,
                    &commands::dfmt_check(&call.tool.binary, absolute.as_path()),
                )?;
                let input = std::fs::read(absolute)
                    .map_err(|err| execution(call.tool_id, format!("read {workspace}: {err}")))?;
                let name = absolute.to_string_lossy();
                findings.extend(parsed(
                    call.tool_id,
                    parse_dfmt(&out.stdout, &out.stderr, out.code, &input, &name),
                )?);
            }
            Ok(findings)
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
            parsed(
                call.tool_id,
                parse_julia_format(&out.stdout, &out.stderr, out.code, &strs),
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
            parsed(
                call.tool_id,
                parse_zig_fmt(&out.stdout, &out.stderr, out.code, &strs),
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
            parsed(
                call.tool_id,
                parse_gersemi(&out.stdout, &out.stderr, out.code, &strs),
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
            parsed(
                call.tool_id,
                parse_docstrfmt(&out.stdout, &out.stderr, out.code, &strs),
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
            parsed(
                call.tool_id,
                parse_mbake(&out.stdout, &out.stderr, out.code, &strs),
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
            Ok(commands::dart_analyze(
                &input.tool.binary,
                &input.scratch_root.join(DART_CACHE_REL),
                &input.scratch_root.join(DART_OPTIONS_REL),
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
        each_file: true,
        id: "dfmt",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "dfmt",
                    "dfmt checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::dfmt_check(&input.tool.binary, file))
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
) -> Result<quality_adapter::exec::ChildOutput, RunnerError> {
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
    P: Fn(&quality_adapter::exec::ChildOutput, &str) -> Result<Vec<FileFinding>, RunnerError>,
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
        hint_dir(tool.config_rel.as_deref(), &cwd_rel),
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
        let syntax = found.finding.severity == quality_adapter::ToolSeverity::Error;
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
        return backend.check_qmllint_delegated(call.tool_id, call.tool, pairs, view);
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
        .map(|real| dx_path::without_verbatim(&real))
        .map_err(|err| execution(tool_id, format!("canonicalize scratch root: {err}")))?;
    let mut files: Vec<(String, PathBuf)> = Vec::with_capacity(call.staged.pairs.len());
    for pair in &call.staged.pairs {
        let workspace = &pair.0;
        let absolute = &pair.1;
        let file = fs::canonicalize(absolute)
            .map(|real| dx_path::without_verbatim(&real))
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
    let cache = root.join(DART_CACHE_REL);
    let invocation = commands::dart_analyze(&call.tool.binary, &cache, &options, &file_refs);
    let out = run(backend, call, &invocation)?;
    let view = if call.capability == "typecheck" {
        DartAnalyzeView::Typecheck
    } else {
        DartAnalyzeView::Lint
    };
    let found = parsed(
        tool_id,
        parse_dart_analyze(
            &out.stdout,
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
    found.finding.start = quality_adapter::TextPosition {
        line: lines,
        column: quality_adapter::column_width(body, encoding) + 1,
    };
}

#[cfg(test)]
mod clamp_tests {
    use quality_adapter::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

    use super::{FileFinding, clamp_to_text};

    fn clamped(text: &str, encoding: ColumnEncoding) -> (TextPosition, Option<u64>) {
        use std::fs;
        let dir = tempfile::tempdir().expect("scratch");
        let path = dir.path().join("BUILD.bazel");
        fs::write(&path, text).expect("write");
        let mut found = FileFinding {
            file: path.to_string_lossy().into_owned(),
            finding: Finding {
                tool_id: "buildifier".to_owned(),
                rule_id: String::new(),
                message: "unexpected end of file".to_owned(),
                severity: ToolSeverity::Error,
                start: TextPosition {
                    line: 99,
                    column: 1,
                },
                end: None,
                suggestions: Vec::new(),
                encoding,
                related: Vec::new(),
            },
        };
        clamp_to_text(&mut found);
        let start = found.finding.start;
        let byte = quality_adapter::line_col_to_byte(text, start.line, start.column, encoding);
        (start, byte)
    }

    #[test]
    fn clamp_lands_on_a_non_ascii_last_line_in_the_finding_units() {
        let text = "x = 1\ny = \"\u{1F600}\u{e9}\"";
        let (start, byte) = clamped(text, ColumnEncoding::Utf16);
        assert_eq!((start.line, start.column), (2, 10));
        assert_eq!(byte, Some(u64::try_from(text.len()).expect("len")));
        for encoding in [
            ColumnEncoding::Scalars,
            ColumnEncoding::Utf8,
            ColumnEncoding::ScalarsTabs { width: 4 },
        ] {
            let (_, other) = clamped(&format!("{text}\t\r"), encoding);
            assert_eq!(
                other,
                Some(u64::try_from(text.len()).expect("len") + 2),
                "{encoding:?}"
            );
        }
    }
}
