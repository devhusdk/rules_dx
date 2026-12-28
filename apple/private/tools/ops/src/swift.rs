use dx_error::tool::{Failure, Outcome, usage};

use crate::xcode::Tools;

pub const PREFIX: &str = "dx-apple-swift";

// Why: the clang of the pinned Swift has no `ld` beside it and otherwise needs one on `PATH`, which the lock tool clears.
const LINKER_DIR: &str = "Toolchains/XcodeDefault.xctoolchain/usr/bin";

#[inline]
pub fn run(tools: &Tools<'_>, args: &[String]) -> Outcome {
    let invocation: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(tool) = invocation.first() else {
        return Err(usage("usage: apple_ops xcrun TOOL [ARG]...".to_owned()));
    };
    let linker = tools
        .developer_dir
        .iter()
        .map(|dir| {
            (
                "COMPILER_PATH".to_owned(),
                dir.join(LINKER_DIR).to_string_lossy().into_owned(),
            )
        })
        .collect();
    tools
        .xcrun_inherit_with(&invocation, linker)
        .map_err(|failure| Failure {
            message: format!("{}; {tool} needs a macOS host with Xcode", failure.message),
            ..failure
        })
}
