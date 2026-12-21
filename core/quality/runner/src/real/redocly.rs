use alloc::collections::BTreeMap;
use quality_adapter::parsers::redocly::parse_redocly;
use quality_finding::common::FileFinding;
use std::path::Path;

use quality_commands::commands;
use quality_commands::launch::ResolvedTool;
use quality_preflight::api_spec_preflight;

use super::check::ToolDef;
use super::{RealBackend, RealTool, RunnerError, StagedPair, StagedScratch, execution, parsed};

pub(super) const TOOL: ToolDef = ToolDef {
    id: "redocly",
    run: |backend, call| backend.check_redocly(call.tool_id, call.tool, call.staged, call.config),
};

impl RealBackend {
    pub(super) fn check_redocly(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
        config: Option<&Path>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        let scratch = &staged.scratch;
        let Some(cfg) = config else {
            return Err(execution(tool_id, "redocly has no config".to_owned()));
        };
        let cfg_text = fs::read_to_string(cfg)
            .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
        api_spec_preflight::check_config(&cfg_text).map_err(|err| execution(tool_id, err))?;
        let every: Vec<&StagedPair> = staged
            .pairs
            .iter()
            .chain(staged.sibling_pairs.iter())
            .chain(staged.resolve_pairs.iter())
            .collect();
        let mut docs = BTreeMap::new();
        for pair in &every {
            let workspace = &pair.0;
            let absolute = &pair.1;
            let bytes = fs::read(absolute)
                .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
            let _unused = docs.insert(
                workspace.clone(),
                String::from_utf8_lossy(&bytes).into_owned(),
            );
        }
        let names: Vec<String> = every
            .iter()
            .map(|pair| pair.1.to_string_lossy().into_owned())
            .collect();
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        let launch = ResolvedTool::direct(tool_id, &tool.binary);
        let mut findings = Vec::new();
        for pair in &staged.pairs {
            let workspace = &pair.0;
            let absolute = &pair.1;
            let problems = api_spec_preflight::check_root(workspace, &docs);
            if !problems.is_empty() {
                findings.extend(problems.into_iter().map(|problem| {
                    quality_parse::preflight_finding(
                        "redocly",
                        &absolute.to_string_lossy(),
                        problem,
                    )
                }));
                continue;
            }
            let invocation = commands::redocly_check(&launch, Path::new(workspace), cfg)
                .map_err(|err| execution(tool_id, err.to_string()))?;
            let out = self.run(tool_id, tool, &invocation, scratch)?;
            let blank = out.stdout.iter().all(u8::is_ascii_whitespace);
            if blank || !matches!(out.code, Some(0i32 | 1i32)) {
                let code = out
                    .code
                    .map_or_else(|| "signal".to_owned(), |code| code.to_string());
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(execution(
                    tool_id,
                    format!("{workspace}: exit {code}: {}", stderr.trim()),
                ));
            }
            let cwd = scratch.root().join(&invocation.cwd_rel);
            findings.extend(parsed(
                tool_id,
                parse_redocly(
                    &out.stdout,
                    out.code,
                    &absolute.to_string_lossy(),
                    &cwd,
                    &strs,
                ),
            )?);
        }
        Ok(findings)
    }
}
