use std::ffi::OsString;
use std::path::Path;

use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, reject, usage};

use crate::simctl::created_template;
use crate::xcode::Tools;

pub const PREFIX: &str = "dx-apple-spawn-test";

const PLATFORM: &str = "Platforms/iPhoneSimulator.platform/Developer";

fn text_vars(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<Vec<(String, String)>, Failure> {
    vars.into_iter()
        .map(|(name, value)| match (name.to_str(), value.to_str()) {
            (Some(name), Some(value)) => Ok((name.to_owned(), value.to_owned())),
            _ => Err(usage(format!(
                "the environment variable {} is not UTF-8, so the simulator cannot pass it to the test",
                name.display()
            ))),
        })
        .collect()
}

fn test_library_vars(developer_dir: &Path) -> [(&'static str, String); 2] {
    let platform = developer_dir.join(PLATFORM);
    let within = |directory: &str| platform.join(directory).to_string_lossy().into_owned();
    [
        ("DYLD_LIBRARY_PATH", within("usr/lib")),
        (
            "DYLD_FALLBACK_FRAMEWORK_PATH",
            [
                within("Library/Frameworks"),
                within("Library/PrivateFrameworks"),
            ]
            .join(":"),
        ),
    ]
}

#[inline]
pub fn run(
    tools: &Tools<'_>,
    binary: &Path,
    directory: &Path,
    args: &[String],
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Outcome {
    let [enter, runtime, device_type, test_args @ ..] = args else {
        return Err(usage(
            "usage: apple_ops spawn-test <simulator_enter> <iOS runtime> <device type> [test argument]...",
        ));
    };
    let vars = text_vars(vars)?;
    let path = vars
        .iter()
        .find(|(name, _)| name == "PATH")
        .map(|(_, value)| ("DX_SIMULATOR_PATH", value.clone()));
    let udid = created_template(tools, device_type, runtime)?.udid;
    let program = binary.to_string_lossy();
    let mut spawn = vec!["simctl", "spawn", "--standalone", &udid, &program];
    spawn.extend(test_args.iter().map(String::as_str));
    let env = [
        ("DYLD_INSERT_LIBRARIES", enter.clone()),
        (
            "DX_SIMULATOR_DIRECTORY",
            directory.to_string_lossy().into_owned(),
        ),
    ]
    .into_iter()
    .chain(path)
    .chain(
        tools
            .developer_dir
            .as_deref()
            .into_iter()
            .flat_map(test_library_vars),
    )
    .map(|(name, value)| (name.to_owned(), value))
    .chain(vars.iter().cloned())
    .map(|(name, value)| (format!("SIMCTL_CHILD_{name}"), value))
    .collect();
    match tools.xcrun_inherit_with(&spawn, env) {
        None => Err(reject(format!(
            "xcrun simctl spawn ended without an exit code, so {program} has no result"
        ))),
        code => Ok(exit_byte(code)),
    }
}
