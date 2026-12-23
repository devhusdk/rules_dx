use quality_finding::common::FileFinding;
use std::path::{Path, PathBuf};

use quality_commands::commands;

use super::check::ToolDef;
use super::split::{CheckInput, SplitCheck};
use super::{RealBackend, RealTool, RunnerError, StagedScratch, execution, parse_child};

const DEFAULT_CONFIG_REL: &str = "dx-cmakelint-default/.cmakelintrc";
const DEFAULT_CONFIG_TEXT: &str = include_str!("../../../configs/cmakelint/config.cmakelintrc");

const CONFIG_KEYS: &[&str] = &["filter=", "spaces=", "linelength="];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[SplitCheck {
    each_file: false,
    id: "cmakelint",
    invocation: Some(|input| {
        let config = match (input.config, planned_default(input)) {
            (Some(path), _) => {
                let text = input
                    .tool
                    .bound_config()
                    .map(String::from_utf8_lossy)
                    .ok_or_else(|| {
                        execution(
                            "cmakelint",
                            format!("no file stages the config {}", path.display()),
                        )
                    })?;
                check_config(&text).map_err(|err| execution("cmakelint", err))?;
                path.to_path_buf()
            }
            (None, Some((path, _))) => path,
            (None, None) => return Err(execution("cmakelint", "no config".to_owned())),
        };
        Ok(commands::cmakelint_check(
            &input.tool.binary,
            input.refs,
            &config,
        ))
    }),
    per_file_on_failure: |_| false,
}];

pub(super) const TOOL: ToolDef = ToolDef {
    id: "cmakelint",
    run: |backend, call| backend.check_cmakelint(call.tool_id, call.tool, call.staged, call.config),
};

impl RealBackend {
    pub(super) fn check_cmakelint(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
        config: Option<&Path>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        if !tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                "cmakelint has no delegated mode".to_owned(),
            ));
        }
        if staged.pairs.is_empty() {
            return Ok(Vec::new());
        }
        let scratch = &staged.scratch;
        let config_path = if let Some(path) = config {
            let text = std::fs::read_to_string(path)
                .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
            check_config(&text).map_err(|err| execution(tool_id, err))?;
            path.to_path_buf()
        } else {
            let default = scratch
                .resolve(Path::new(DEFAULT_CONFIG_REL))
                .map_err(|err| execution(tool_id, format!("scratch config: {err}")))?;
            if let Some(parent) = default.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| execution(tool_id, format!("scratch config: {err}")))?;
            }
            std::fs::write(&default, DEFAULT_CONFIG_TEXT)
                .map_err(|err| execution(tool_id, format!("scratch config: {err}")))?;
            default
        };
        let linted: Vec<&Path> = staged.pairs.iter().map(|pair| pair.1.as_path()).collect();
        let invocation = commands::cmakelint_check(&tool.binary, &linted, &config_path);
        let out = self.run(tool_id, tool, &invocation, scratch)?;
        let names: Vec<String> = linted
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        parse_child(tool_id, "cmakelint", out, &strs, scratch.root())
    }
}

fn check_config(text: &str) -> Result<(), String> {
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "quiet" {
            return Err(format!(
                "cmakelint config line {}: `quiet` is not supported because it drops the summary dx checks",
                index + 1
            ));
        }
        if !CONFIG_KEYS.iter().any(|key| line.starts_with(key)) {
            return Err(format!(
                "cmakelint config line {}: {line:?} is not one of {}; cmakelint would silently ignore it",
                index + 1,
                CONFIG_KEYS.join(", ")
            ));
        }
    }
    Ok(())
}

pub(super) fn planned_default(input: &CheckInput<'_>) -> Option<(PathBuf, &'static str)> {
    input.config.is_none().then(|| {
        let mut path = input.scratch_root.to_path_buf();
        path.extend(Path::new(DEFAULT_CONFIG_REL).components());
        (path, DEFAULT_CONFIG_TEXT)
    })
}

#[cfg(test)]
mod tests {
    use super::check_config;

    #[test]
    fn config_allows_comments_and_the_three_keys() {
        check_config("# c\n\nfilter=-whitespace/indent\nspaces=4\n  linelength=100\n").unwrap();
        check_config("").unwrap();
    }

    #[test]
    fn config_rejects_quiet_and_unknown_keys() {
        assert!(check_config("quiet\n").is_err());
        assert!(check_config("spaces=4\nquiet\n").is_err());
        assert!(check_config("spacs=4\n").is_err());
        assert!(check_config("filter -a\n").is_err());
    }
}
