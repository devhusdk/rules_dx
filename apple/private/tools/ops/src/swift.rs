use dx_error::exit_byte;
use dx_error::tool::{Outcome, missing, usage};

use crate::xcode::{Tools, XCRUN};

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
    match tools.xcrun_inherit_with(&invocation, linker) {
        None => Err(missing(format!(
            "cannot start {XCRUN}; {tool} needs a macOS host with Xcode"
        ))),
        code => Ok(exit_byte(code)),
    }
}
