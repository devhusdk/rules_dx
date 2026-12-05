//! Subcommand shim that runs the `qt_rust_bridge` generator.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

const SUBCOMMAND: &str = "qt_rust_bridge";
const EXIT_USAGE: u8 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        return ExitCode::from(EXIT_USAGE);
    }
    let forwarded: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    ExitCode::from(u8::try_from(qt_rust_bridge::run_process(&forwarded) & 0xff).unwrap_or(1))
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
