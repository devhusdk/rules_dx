use super::check::{CheckCall, ToolDef};
use super::split::{SplitCheck, required_config};
use super::{Invocation, Path, RealBackend, RunnerError, commands, execution, parsed};
use quality_adapter::parsers::asciidoctor::parse_asciidoctor;
use quality_adapter::parsers::hlint::parse_hlint;
use quality_adapter::parsers::jsonnet_lint::parse_jsonnet_lint;
use quality_adapter::parsers::jsonnetfmt::parse_jsonnetfmt;
use quality_adapter::parsers::perlcritic::parse_perlcritic;
use quality_adapter::parsers::typstyle::parse_typstyle;
use quality_adapter::parsers::xml_check::parse_xml_check;

/// Tools that check every file in one process and parse its output.
pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "asciidoctor",
        run: |backend, call| {
            let mut findings = Vec::new();
            for pair in &call.staged.pairs {
                let out = run(
                    backend,
                    call,
                    &commands::asciidoctor_check(&call.tool.binary, &pair.1),
                )?;
                findings.extend(parsed(
                    call.tool_id,
                    parse_asciidoctor(&out.stderr, out.code, &pair.1.to_string_lossy()),
                )?);
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "hlint",
        run: |backend, call| {
            let Some(config) = call.config else {
                return Err(execution(
                    call.tool_id,
                    "hlint needs a config path".to_owned(),
                ));
            };
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::hlint_check(&call.tool.binary, &refs, config),
            )?;
            parsed(
                call.tool_id,
                parse_hlint(&out.stdout, &out.stderr, out.code, &strs),
            )
        },
    },
    ToolDef {
        id: "xml_check",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::xml_check(&call.tool.binary, &refs),
            )?;
            parsed(call.tool_id, parse_xml_check(&out.stdout, out.code, &strs))
        },
    },
    ToolDef {
        id: "jsonnet_lint",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::jsonnet_lint_check(&call.tool.binary, &refs),
            )?;
            parsed(
                call.tool_id,
                parse_jsonnet_lint(&out.stdout, &out.stderr, out.code, &strs),
            )
        },
    },
    ToolDef {
        id: "jsonnetfmt",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::jsonnetfmt_check(&call.tool.binary, &refs),
            )?;
            parsed(
                call.tool_id,
                parse_jsonnetfmt(&out.stdout, &out.stderr, out.code, &strs),
            )
        },
    },
    ToolDef {
        id: "perlcritic",
        run: |backend, call| {
            let Some(config) = call.config else {
                return Err(execution(
                    call.tool_id,
                    "perlcritic needs a profile; dx binds one".to_owned(),
                ));
            };
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::perlcritic_check(&call.tool.binary, &refs, config),
            )?;
            parsed(call.tool_id, parse_perlcritic(&out.stdout, out.code, &strs))
        },
    },
    ToolDef {
        id: "typstyle",
        run: |backend, call| {
            let (refs, names) = paths(call);
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let out = run(
                backend,
                call,
                &commands::typstyle_check(&call.tool.binary, &refs),
            )?;
            let cwd_rel = RealBackend::cwd_rel(call.tool_id, call.tool.config_rel.as_deref());
            let cwd = call.staged.scratch.root().join(&cwd_rel);
            parsed(
                call.tool_id,
                parse_typstyle(&out.stdout, &out.stderr, out.code, &strs, &cwd),
            )
        },
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: true,
        id: "asciidoctor",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "asciidoctor",
                    "asciidoctor converts one document per spawn".to_owned(),
                ));
            };
            Ok(commands::asciidoctor_check(&input.tool.binary, file))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "hlint",
        invocation: Some(|input| {
            Ok(commands::hlint_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "hlint")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "jsonnet_lint",
        invocation: Some(|input| Ok(commands::jsonnet_lint_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "jsonnetfmt",
        invocation: Some(|input| Ok(commands::jsonnetfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "perlcritic",
        invocation: Some(|input| {
            Ok(commands::perlcritic_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "perlcritic")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "typstyle",
        invocation: Some(|input| Ok(commands::typstyle_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "xml_check",
        invocation: Some(|input| Ok(commands::xml_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
];

pub(super) fn paths<'a>(call: &'a CheckCall<'a>) -> (Vec<&'a Path>, Vec<String>) {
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
