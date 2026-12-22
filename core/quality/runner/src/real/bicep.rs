use quality_commands::commands;
use quality_finding::common::FileFinding;

use super::check::ToolDef;
use super::split::SplitCheck;
use super::{
    RealBackend, RealTool, RunnerError, StagedPair, StagedScratch, execution, parse_child_in,
};
use std::fs;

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
        let names: Vec<String> = staged
            .pairs
            .iter()
            .map(|pair| pair.1.to_string_lossy().into_owned())
            .collect();
        let around_pairs: Vec<&StagedPair> = staged
            .sibling_pairs
            .iter()
            .chain(&staged.resolve_pairs)
            .collect();
        let around_names: Vec<String> = around_pairs
            .iter()
            .map(|pair| pair.1.to_string_lossy().into_owned())
            .collect();
        let staged_names: Vec<&str> = names.iter().map(String::as_str).collect();
        let around: Vec<(&str, &str)> = around_names
            .iter()
            .zip(&around_pairs)
            .map(|(name, pair)| (name.as_str(), pair.0.as_str()))
            .collect();
        let steps = parsers(capability);
        let mut findings = Vec::new();
        for (pair, name) in staged.pairs.iter().zip(&staged_names) {
            let workspace = &pair.0;
            let absolute = &pair.1;
            let input = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            for parser in steps {
                let invocation = if *parser == "bicep_format" {
                    commands::bicep_format_check(&tool.binary, absolute)
                } else {
                    commands::bicep_lint_check(&tool.binary, absolute)
                };
                let out = self.run(tool_id, tool, &invocation, scratch)?;
                findings.extend(parse_child_in(
                    tool_id,
                    parser,
                    out,
                    &quality_parse::Batch {
                        around: &around,
                        config: None,
                        cwd: scratch.root(),
                        docs: &[],
                        names: &[name],
                        rels: &[workspace.as_str()],
                        staged: &staged_names,
                        subject: None,
                        texts: &[&input],
                    },
                )?);
            }
        }
        Ok(findings)
    }
}

pub(super) fn parsers(capability: &str) -> &'static [&'static str] {
    if capability == "format" {
        &["bicep_format", "bicep_syntax"]
    } else {
        &["bicep"]
    }
}
