use super::check::{CheckCall, ToolDef};
use super::split::{SplitCheck, required_config};
use super::{
    Invocation, Path, RealBackend, RunnerError, commands, execution, parse_child, parse_staged,
};
use quality_finding::common::FileFinding;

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
            let (refs, _) = paths(call);
            let invocation = commands::hlint_check(&call.tool.binary, &refs, config);
            parse(backend, call, &invocation)
        },
    },
    ToolDef {
        id: "xml_check",
        run: |backend, call| {
            let (refs, _) = paths(call);
            parse(
                backend,
                call,
                &commands::xml_check(&call.tool.binary, &refs),
            )
        },
    },
    ToolDef {
        id: "jsonnet_lint",
        run: |backend, call| {
            let (refs, _) = paths(call);
            let invocation = commands::jsonnet_lint_check(&call.tool.binary, &refs);
            parse(backend, call, &invocation)
        },
    },
    ToolDef {
        id: "jsonnetfmt",
        run: |backend, call| {
            let (refs, _) = paths(call);
            let invocation = commands::jsonnetfmt_check(&call.tool.binary, &refs);
            parse(backend, call, &invocation)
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
            let (refs, _) = paths(call);
            let invocation = commands::perlcritic_check(&call.tool.binary, &refs, config);
            let out = backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
            parse_staged(call, call.tool_id, out, true)
        },
    },
    ToolDef {
        id: "typstyle",
        run: |backend, call| {
            let (refs, _) = paths(call);
            parse(
                backend,
                call,
                &commands::typstyle_check(&call.tool.binary, &refs),
            )
        },
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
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

pub(super) fn parser(tool_id: &str) -> Option<&'static str> {
    TOOLS.iter().map(|tool| tool.id).find(|id| *id == tool_id)
}

fn parse(
    backend: &RealBackend,
    call: &CheckCall<'_>,
    invocation: &Invocation,
) -> Result<Vec<FileFinding>, RunnerError> {
    let (_, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let out = backend.run(call.tool_id, call.tool, invocation, &call.staged.scratch)?;
    parse_child(
        call.tool_id,
        call.tool_id,
        out,
        &strs,
        call.staged.scratch.root(),
    )
}
