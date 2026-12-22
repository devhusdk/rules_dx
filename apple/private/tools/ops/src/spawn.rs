use std::ffi::OsString;
use std::path::Path;

use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, reject, usage};

use crate::simctl::template;
use crate::xcode::Tools;

pub const PREFIX: &str = "dx-apple-spawn-test";

fn child_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<Vec<(String, String)>, Failure> {
    vars.into_iter()
        .map(|(name, value)| match (name.to_str(), value.to_str()) {
            (Some(name), Some(value)) => Ok((format!("SIMCTL_CHILD_{name}"), value.to_owned())),
            _ => Err(usage(format!(
                "the environment variable {} is not UTF-8, so the simulator cannot pass it to the test",
                name.display()
            ))),
        })
        .collect()
}

#[inline]
pub fn run(
    tools: &Tools<'_>,
    binary: &Path,
    args: &[String],
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Outcome {
    let [runtime, device_type, test_args @ ..] = args else {
        return Err(usage(
            "usage: apple_ops spawn-test <iOS runtime> <device type> [test argument]...",
        ));
    };
    let env = child_env(vars)?;
    let udid = template(tools, device_type, runtime)?;
    let program = binary.to_string_lossy();
    let mut spawn = vec!["simctl", "spawn", &udid, &program];
    spawn.extend(test_args.iter().map(String::as_str));
    match tools.xcrun_inherit_with(&spawn, env) {
        None => Err(reject(format!(
            "xcrun simctl spawn ended without an exit code, so {program} has no result"
        ))),
        code => Ok(exit_byte(code)),
    }
}
