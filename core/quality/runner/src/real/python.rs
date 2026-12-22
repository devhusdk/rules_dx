use quality_commands::commands;
use quality_finding::common::FileFinding;

use super::check::{CheckCall, ToolDef};
use super::explicit_steps::ty_search_dirs;
use super::split::SplitCheck;
use super::{
    Invocation, Path, PathBuf, RealBackend, RealTool, RunnerError, StagedPair, execution,
    parse_child, parse_known, parse_read,
};

const PARSED: &[&str] = &["notebook_outputs", "pydoclint", "ruff"];

pub(super) fn parser(tool_id: &str, capability: &str) -> Option<&'static str> {
    match (tool_id, capability) {
        ("ruff", "format") => Some("ruff_format"),
        _ => PARSED.iter().copied().find(|id| *id == tool_id),
    }
}

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "ruff",
        run: |backend, call| {
            let tool = call.tool;
            let format = call.capability == "format";
            let parser = if format { "ruff_format" } else { "ruff" };
            RealBackend::check_notebooks(call.tool_id, &call.staged.pairs)?;
            backend.check_files(
                call.tool_id,
                tool,
                &call.staged.scratch,
                &call.staged.pairs,
                |files| {
                    Ok(ruff_check_invocation(
                        tool,
                        format,
                        files,
                        call.config,
                        None,
                    ))
                },
                |out, names| parse_read(call, parser, out, names),
            )
        },
    },
    ToolDef {
        id: "notebook_outputs",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            RealBackend::check_notebooks(tool_id, &call.staged.pairs)?;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                &call.staged.pairs,
                |files| Ok(commands::notebook_outputs_check(&tool.binary, files)),
                |out, names| {
                    parse_child(
                        tool_id,
                        "notebook_outputs",
                        out.clone(),
                        names,
                        scratch.root(),
                    )
                },
            )
        },
    },
    ToolDef {
        id: "ty",
        run: run_ty,
    },
    ToolDef {
        id: "pydoclint",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            backend.check_files(
                tool_id,
                tool,
                scratch,
                pairs,
                |files| Ok(commands::pydoclint_check(&tool.binary, files, call.config)),
                |out, names| parse_child(tool_id, "pydoclint", out.clone(), names, scratch.root()),
            )
        },
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "notebook_outputs",
        invocation: Some(|input| {
            Ok(commands::notebook_outputs_check(
                &input.tool.binary,
                input.refs,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "pydoclint",
        invocation: Some(|input| {
            Ok(commands::pydoclint_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ruff",
        invocation: Some(|input| {
            Ok(ruff_check_invocation(
                input.tool,
                input.capability == "format",
                input.refs,
                input.config,
                Some(input.dirs),
            ))
        }),
        per_file_on_failure: |_| false,
    },
];

pub(super) fn is_notebook(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()) == Some("ipynb")
}

pub(super) fn notebook_text(
    tool_id: &str,
    workspace: &str,
    bytes: Vec<u8>,
) -> Result<String, RunnerError> {
    let text = String::from_utf8(bytes).map_err(|err| {
        execution(
            tool_id,
            format!("{workspace}: notebook is not UTF-8: {err}"),
        )
    })?;
    let readable = if tool_id == "notebook_outputs" {
        quality_notebook::validate(&text)
    } else {
        quality_notebook::preflight(&text)
    };
    match readable {
        Ok(_) => Ok(text),
        Err(err) => Err(execution(tool_id, format!("{workspace}: {err}"))),
    }
}

impl RealBackend {
    pub(super) fn check_notebooks(
        tool_id: &str,
        pairs: &[(String, PathBuf)],
    ) -> Result<(), RunnerError> {
        Self::read_notebooks(tool_id, pairs).map(drop)
    }

    pub(super) fn read_notebooks(
        tool_id: &str,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<(String, String)>, RunnerError> {
        let mut notebooks = Vec::new();
        for pair in pairs {
            let (workspace, absolute) = (&pair.0, &pair.1);
            if !is_notebook(absolute) {
                continue;
            }
            let bytes = std::fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("{workspace}: read notebook: {err}")))?;
            let text = notebook_text(tool_id, workspace, bytes)?;
            notebooks.push((absolute.to_string_lossy().into_owned(), text));
        }
        Ok(notebooks)
    }
}

pub(super) fn ruff_check_invocation(
    tool: &RealTool,
    format: bool,
    files: &[&Path],
    config: Option<&Path>,
    dirs: Option<&str>,
) -> Invocation {
    let cwd_rel = RealBackend::cwd_rel("ruff", tool.config_rel.as_deref());
    if format {
        commands::ruff_format_check(&tool.binary, files, config, dirs, &cwd_rel)
    } else {
        commands::ruff_check(&tool.binary, files, config, dirs, &cwd_rel)
    }
}

fn run_ty(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let notebooks = RealBackend::read_notebooks(tool_id, pairs)?;
    let mut checked: Vec<PathBuf> = Vec::with_capacity(pairs.len());
    for (workspace, absolute) in pairs {
        let key = absolute.to_string_lossy();
        let Some((_, text)) = notebooks.iter().find(|known| known.0 == key) else {
            checked.push(absolute.clone());
            continue;
        };
        let script = quality_notebook::Notebook::parse(text)
            .map_err(|err| execution(tool_id, format!("{workspace}: {err}")))?
            .python_script()
            .ok_or_else(|| execution(tool_id, format!("{workspace}: unreadable cell source")))?;
        let mut script_name = absolute.clone().into_os_string();
        script_name.push(".py");
        let script_path = PathBuf::from(script_name);
        std::fs::write(&script_path, &script.source)
            .map_err(|err| execution(tool_id, format!("{workspace}: write cell script: {err}")))?;
        checked.push(script_path);
    }
    let resolved: Vec<PathBuf> = call
        .staged
        .resolve_pairs
        .iter()
        .map(|known| known.1.clone())
        .collect();
    let dirs = ty_search_dirs(&checked, &resolved, &tool.search_paths);
    let dir_refs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
    let refs: Vec<&Path> = checked.iter().map(PathBuf::as_path).collect();
    let invocation = commands::ty_check(&tool.binary, &refs, &dir_refs, call.config);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let every: Vec<&StagedPair> = pairs.iter().collect();
    parse_known(call, "ty", out, &every)
}
