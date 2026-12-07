use quality_adapter::parsers::common::FileFinding;
use quality_adapter::parsers::weeder::parse_weeder;
use quality_commands::commands;

use super::check::ToolDef;
use super::{Path, RealBackend, RealTool, RunnerError, StagedScratch, execution, parsed};
use std::fs;

pub(super) const HIE_REL: &str = "weeder.hie";
pub(super) const CONFIG_FILE: &str = "weeder.toml";
pub(super) const DEFAULT_CONFIG: &str =
    "roots = [\"^Main\\\\.main$\"]\ntype-class-roots = true\nunused-types = false\n";

pub(super) const TOOL: ToolDef = ToolDef {
    id: "weeder",
    run: |backend, call| backend.check_weeder(call.tool_id, call.tool, call.staged),
};

impl RealBackend {
    pub(super) fn check_weeder(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let scratch = &staged.scratch;
        let hie = scratch
            .resolve(Path::new(HIE_REL))
            .map_err(|err| execution(tool_id, format!("hie directory: {err}")))?;
        if !hie.is_dir() {
            return Err(execution(
                tool_id,
                "the target wrote no .hie files; weeder needs the Haskell compile replay"
                    .to_owned(),
            ));
        }
        let config = scratch.root().join(CONFIG_FILE);
        fs::write(&config, DEFAULT_CONFIG)
            .map_err(|err| execution(tool_id, format!("weeder config: {err}")))?;
        let invocation = commands::weeder_check(&tool.binary, &config, &hie);
        let out = self.run(tool_id, tool, &invocation, scratch)?;
        let names: Vec<&str> = staged.pairs.iter().map(|entry| entry.0.as_str()).collect();
        let mut findings = parsed(
            tool_id,
            parse_weeder(&out.stdout, &out.stderr, out.code, &names),
        )?;
        for found in &mut findings {
            if let Some(pair) = staged.pairs.iter().find(|pair| pair.0 == found.file) {
                found.file = pair.1.to_string_lossy().into_owned();
            }
        }
        Ok(findings)
    }
}
