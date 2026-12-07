use quality_adapter::parsers::bicep::{bicep_syntax_error, parse_bicep_format, parse_bicep_lint};
use quality_adapter::parsers::common::FileFinding;
use quality_commands::commands;

use super::check::ToolDef;
use super::split::SplitCheck;
use super::{RealBackend, RealTool, RunnerError, StagedScratch, execution, parsed};
use std::fs;

const UNRESTORED_HINT: &str =
    " (declare the module with bicep.registry_module in MODULE.bazel and add it to deps)";

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: true,
    id: "bicep",
    invocation: Some(|input| {
        let Some(file) = super::sole(input.refs) else {
            return Err(execution(
                "bicep",
                "bicep checks one file per spawn".to_owned(),
            ));
        };
        Ok(if input.capability == "format" {
            commands::bicep_format_check(&input.tool.binary, file)
        } else {
            commands::bicep_lint_check(&input.tool.binary, file)
        })
    }),
    per_file_on_failure: |_| false,
};

pub(super) const TOOL: ToolDef = ToolDef {
    id: "bicep",
    run: |backend, call| backend.check_bicep(call.tool_id, call.tool, call.capability, call.staged),
};

impl RealBackend {
    pub(super) fn check_bicep(
        &self,
        tool_id: &str,
        tool: &RealTool,
        capability: &str,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        if !tool.upstream_diagnostics.is_empty() {
            return Err(execution(tool_id, "bicep has no delegated mode".to_owned()));
        }
        let scratch = &staged.scratch;
        let mut findings = Vec::new();
        let mut known_paths: Vec<String> = staged
            .pairs
            .iter()
            .chain(staged.resolve_pairs.iter())
            .map(|pair| pair.1.to_string_lossy().into_owned())
            .collect();
        known_paths.dedup();
        let known: Vec<&str> = known_paths.iter().map(String::as_str).collect();
        if capability == "format" {
            for pair in &staged.pairs {
                let workspace = &pair.0;
                let absolute = &pair.1;
                let invocation = commands::bicep_format_check(&tool.binary, absolute);
                let out = self.run(tool_id, tool, &invocation, scratch)?;
                let input = fs::read(absolute)
                    .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
                let file = absolute.to_string_lossy();
                findings.extend(parsed(
                    tool_id,
                    parse_bicep_format(&out.stdout, &out.stderr, out.code, &input, &file),
                )?);
                let lint_invocation = commands::bicep_lint_check(&tool.binary, absolute);
                let lint_out = self.run(tool_id, tool, &lint_invocation, scratch)?;
                let linted = parsed(
                    tool_id,
                    parse_bicep_lint(&lint_out.stdout, lint_out.code, &known),
                )?;
                if let Some(error) = bicep_syntax_error(&linted, &file) {
                    let start = error.finding.start;
                    return Err(execution(
                        tool_id,
                        format!(
                            "{workspace}:{}:{} does not parse: {} {}",
                            start.line, start.column, error.finding.rule_id, error.finding.message
                        ),
                    ));
                }
            }
            return Ok(findings);
        }
        for pair in &staged.pairs {
            let workspace = &pair.0;
            let absolute = &pair.1;
            let invocation = commands::bicep_lint_check(&tool.binary, absolute);
            let out = self.run(tool_id, tool, &invocation, scratch)?;
            let reported = parsed(tool_id, parse_bicep_lint(&out.stdout, out.code, &known))?;
            let own = absolute.to_string_lossy();
            let had_results = !reported.is_empty();
            let mut mine: Vec<FileFinding> = reported
                .into_iter()
                .filter(|found| found.file == own)
                .collect();
            if mine.is_empty() && had_results && out.code != Some(0i32) {
                return Err(execution(
                    tool_id,
                    format!("bicep lint failed in a module that {workspace} references"),
                ));
            }
            for found in &mut mine {
                if found.finding.message.contains("has not been restored") {
                    found.finding.message.push_str(UNRESTORED_HINT);
                }
            }
            findings.extend(mine);
        }
        Ok(findings)
    }
}
