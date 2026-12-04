//! Subcommand shim for the Bicep lock resolver.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process;

const SUBCOMMAND: &str = "bicep_lock";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut raw = env::args_os().skip(1);
    if raw.next().is_none_or(|arg| arg != SUBCOMMAND) {
        let _written = writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        );
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = raw.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(bicep_lock::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
