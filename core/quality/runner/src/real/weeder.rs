use quality_commands::commands;
use quality_finding::common::FileFinding;

use super::check::{CheckCall, ToolDef};
use super::{Path, RealBackend, RunnerError, execution, parse_staged};
use std::fs;

pub(super) const HIE_REL: &str = "weeder.hie";
pub(super) const CONFIG_FILE: &str = "weeder.toml";
pub(super) const DEFAULT_CONFIG: &str =
    "roots = [\"^Main\\\\.main$\"]\ntype-class-roots = true\nunused-types = false\n";

pub(super) const TOOL: ToolDef = ToolDef {
    id: "weeder",
    run: |backend, call| backend.check_weeder(call),
};

impl RealBackend {
    pub(super) fn check_weeder(
        &self,
        call: &CheckCall<'_>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let CheckCall {
            staged,
            tool,
            tool_id,
            ..
        } = *call;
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
        parse_staged(call, "weeder", out, false)
    }
}
