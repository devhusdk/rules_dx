use quality_adapter::parsers::cfn_lint::parse_cfn_lint;
use quality_adapter::parsers::common::FileFinding;
use std::path::Path;

use quality_adapter::{ColumnEncoding, Finding, TextPosition, ToolSeverity};
use quality_commands::commands;
use quality_preflight::cloudformation_preflight::{self, Problem};

use super::check::ToolDef;
use super::split::SplitCheck;
use super::{RealBackend, RealTool, RunnerError, StagedScratch, execution, parsed};

pub(super) const EMPTY_CONFIG_REL: &str = "dx-cfn-lint/empty.yaml";

pub(super) const TOOL: ToolDef = ToolDef {
    id: "cfn_lint",
    run: |backend, call| backend.check_cfn_lint(call.tool_id, call.tool, call.staged, call.config),
};

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: false,
    id: "cfn_lint",
    invocation: Some(|input| {
        let empty = input.scratch_root.join(EMPTY_CONFIG_REL);
        let config = match input.config {
            Some(path) => {
                let text = input
                    .tool
                    .bound_config()
                    .map(String::from_utf8_lossy)
                    .ok_or_else(|| {
                        execution("cfn_lint", "cfn_lint has no bound config".to_owned())
                    })?;
                cloudformation_preflight::check_config(&text)
                    .map_err(|err| execution("cfn_lint", err))?;
                path
            }
            None => empty.as_path(),
        };
        Ok(commands::cfn_lint_check(
            &input.tool.binary,
            input.refs,
            config,
        ))
    }),
    per_file_on_failure: |_| false,
};

impl RealBackend {
    pub(super) fn check_cfn_lint(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
        config: Option<&Path>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        if !tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                "cfn_lint has no delegated mode".to_owned(),
            ));
        }
        let scratch = &staged.scratch;
        let config_path = if let Some(path) = config {
            let text = fs::read_to_string(path)
                .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
            cloudformation_preflight::check_config(&text).map_err(|err| execution(tool_id, err))?;
            path.to_path_buf()
        } else {
            let empty = scratch
                .resolve(Path::new(EMPTY_CONFIG_REL))
                .map_err(|err| execution(tool_id, format!("scratch config: {err}")))?;
            if let Some(parent) = empty.parent() {
                fs::create_dir_all(parent)
                    .map_err(|err| execution(tool_id, format!("scratch config: {err}")))?;
            }
            fs::write(&empty, b"")
                .map_err(|err| execution(tool_id, format!("scratch config: {err}")))?;
            empty
        };
        let mut findings = Vec::new();
        let mut linted: Vec<&Path> = Vec::new();
        for pair in &staged.pairs {
            let workspace = &pair.0;
            let absolute = &pair.1;
            let bytes = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            match cloudformation_preflight::check_template(workspace, &bytes) {
                Some(problem) => findings.push(preflight_finding(absolute, problem)),
                None => linted.push(absolute.as_path()),
            }
        }
        if linted.is_empty() {
            return Ok(findings);
        }
        for path in linted.iter().copied().chain([config_path.as_path()]) {
            if path.to_string_lossy().contains(['*', '?', '[']) {
                return Err(execution(
                    tool_id,
                    format!(
                        "cfn-lint would glob the path {}; move the workspace out of a directory with * ? [ in its name",
                        path.display()
                    ),
                ));
            }
        }
        let invocation = commands::cfn_lint_check(&tool.binary, &linted, &config_path);
        let out = self.run(tool_id, tool, &invocation, scratch)?;
        let names: Vec<String> = linted
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        findings.extend(parsed(
            tool_id,
            parse_cfn_lint(&out.stdout, &out.stderr, out.code, &strs),
        )?);
        Ok(findings)
    }
}

fn preflight_finding(file: &Path, problem: Problem) -> FileFinding {
    FileFinding {
        file: file.to_string_lossy().into_owned(),
        finding: Finding {
            tool_id: "cfn_lint".to_owned(),
            rule_id: problem.rule.to_owned(),
            message: problem.message,
            severity: ToolSeverity::Error,
            start: TextPosition {
                line: problem.line,
                column: problem.column,
            },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}
