use dx_error::exit_byte;
use dx_error::tool::{Outcome, missing, usage};

use crate::xcode::{Tools, XCRUN};

pub const PREFIX: &str = "dx-apple-swift";

#[inline]
pub fn run(tools: &Tools<'_>, args: &[String]) -> Outcome {
    let invocation: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(tool) = invocation.first() else {
        return Err(usage("usage: apple_ops xcrun TOOL [ARG]...".to_owned()));
    };
    match tools.xcrun_inherit(&invocation) {
        None => Err(missing(format!(
            "cannot start {XCRUN}; {tool} needs a macOS host with Xcode"
        ))),
        code => Ok(exit_byte(code)),
    }
}
