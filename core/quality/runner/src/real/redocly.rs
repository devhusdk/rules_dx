use quality_commands::commands;
use quality_commands::launch::ResolvedTool;
use quality_finding::common::FileFinding;
use quality_preflight::api_spec_preflight;
use std::fs;
use std::path::Path;

use super::check::{CheckCall, ToolDef};
use super::{RealBackend, RunnerError, execution, parse_known};

pub(super) const TOOL: ToolDef = ToolDef {
    id: "redocly",
    run: check,
};

fn check(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let config = call
        .config
        .ok_or_else(|| execution(tool_id, "redocly has no config".to_owned()))?;
    let text = fs::read_to_string(config)
        .map_err(|err| execution(tool_id, format!("read config: {err}")))?;
    api_spec_preflight::check_config(&text).map_err(|err| execution(tool_id, err))?;
    let launch = ResolvedTool::direct(tool_id, &call.tool.binary);
    let mut findings = Vec::new();
    for pair in &call.staged.pairs {
        let invocation = commands::redocly_check(&launch, Path::new(&pair.0), config)
            .map_err(|err| execution(tool_id, err.to_string()))?;
        let out = backend.run(tool_id, call.tool, &invocation, &call.staged.scratch)?;
        findings.extend(parse_known(call, "redocly", out, &[pair])?);
    }
    Ok(findings)
}
