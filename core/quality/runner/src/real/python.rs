use core::str::from_utf8;
use quality_commands::commands::{self, RuffConfig};
use quality_notebook::NotebookError;

use super::split::SplitCheck;
use super::{Invocation, Path, RealBackend, RealTool, RunnerError, execution};

const PARSED: &[&str] = &["notebook_outputs", "pydoclint", "ruff"];

pub(super) fn parser(tool_id: &str, capability: &str) -> Option<&'static str> {
    match (tool_id, capability) {
        ("ruff", "format") => Some("ruff_format"),
        _ => PARSED.iter().copied().find(|id| *id == tool_id),
    }
}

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

pub(super) fn checks_notebook(
    tool_id: &str,
    workspace: &str,
    bytes: &[u8],
) -> Result<bool, RunnerError> {
    let text = from_utf8(bytes).map_err(|err| {
        execution(
            tool_id,
            format!("{workspace}: notebook is not UTF-8: {err}"),
        )
    })?;
    let readable = if tool_id == "notebook_outputs" {
        quality_notebook::validate(text)
    } else {
        quality_notebook::preflight(text)
    };
    match readable {
        Ok(_) => Ok(true),
        Err(NotebookError::Language(_)) => Ok(false),
        Err(err) => Err(execution(tool_id, format!("{workspace}: {err}"))),
    }
}

pub(super) fn ruff_config<'path>(
    tool: &RealTool,
    config: Option<&'path Path>,
) -> RuffConfig<'path> {
    match (tool.config_rel.as_deref(), config) {
        (Some("ruff.toml" | ".ruff.toml"), _) => RuffConfig::Nearest,
        (_, Some(path)) => RuffConfig::File(path),
        (_, None) => RuffConfig::Isolated,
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
    let ruff_config = ruff_config(tool, config);
    if format {
        commands::ruff_format_check(&tool.binary, files, ruff_config, dirs, &cwd_rel)
    } else {
        commands::ruff_check(&tool.binary, files, ruff_config, dirs, &cwd_rel)
    }
}
