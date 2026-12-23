use quality_commands::commands;

use super::split::SplitCheck;
use super::{Invocation, Path, RealBackend, RealTool, RunnerError, Scratch, missing_base};

const TOOL_ID: &str = "rustfmt";

pub(super) const SPLIT: SplitCheck = SplitCheck {
    each_file: false,
    id: "rustfmt",
    invocation: Some(|input| {
        RealBackend::rustfmt_invocation(input.tool, input.refs, input.config, true)
    }),
    per_file_on_failure: |_| false,
};

impl RealBackend {
    pub(super) fn rustfmt_fix_invocation(
        tool: &RealTool,
        refs: &[&Path],
        scratch: &Scratch,
    ) -> Result<Invocation, RunnerError> {
        let config = Self::config_abs(TOOL_ID, tool, scratch)?;
        Self::rustfmt_invocation(tool, refs, config.as_deref(), false)
    }

    pub(super) fn rustfmt_invocation(
        tool: &RealTool,
        refs: &[&Path],
        config: Option<&Path>,
        check: bool,
    ) -> Result<Invocation, RunnerError> {
        let Some(cfg) = config else {
            return Err(missing_base(TOOL_ID));
        };
        Ok(commands::rustfmt(
            &tool.binary,
            refs,
            cfg,
            Self::rustfmt_edition(tool)?,
            check,
        ))
    }
}
