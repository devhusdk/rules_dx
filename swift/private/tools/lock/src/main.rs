//! Command-line entry point of the Swift lock tool.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::io::{self, Write as _};
use std::process::ExitCode;

const SUBCOMMAND: &str = "swift_lock";
const EXIT_USAGE: u8 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() -> ExitCode {
    let mut raw = std::env::args_os().skip(1);
    if raw.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        return ExitCode::from(EXIT_USAGE);
    }
    let args: Vec<String> = raw.map(|arg| arg.to_string_lossy().into_owned()).collect();
    let code = swift_lock::run_process(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
