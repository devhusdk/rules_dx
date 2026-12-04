use super::check::{CheckCall, ToolDef};
use super::{Invocation, Path, RealBackend, RunnerError, commands, execution, parsed};
use quality_adapter::parsers::hlint::parse_hlint;
use quality_adapter::parsers::jsonnet_lint::parse_jsonnet_lint;
use quality_adapter::parsers::jsonnetfmt::parse_jsonnetfmt;
use quality_adapter::parsers::perlcritic::parse_perlcritic;
use quality_adapter::parsers::typstyle::parse_typstyle;
use quality_adapter::parsers::xml_check::parse_xml_check;

pub(super) fn paths<'a>(call: &'a CheckCall<'a>) -> (Vec<&'a Path>, Vec<String>) {
    let refs = call
        .staged
        .pairs
        .iter()
        .map(|(_, absolute)| absolute.as_path())
        .collect();
    let names = call
        .staged
        .pairs
        .iter()
        .map(|(_, absolute)| absolute.to_string_lossy().into_owned())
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

/// Tools that check every file in one process and parse its output.
pub(super) const TOOLS: &[ToolDef] = &[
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
            // perlcritic exits 3 on a file it cannot read, so it is never a clean run.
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
