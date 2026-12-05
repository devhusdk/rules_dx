//! The `fortran_lock` subcommand entry point.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process;

const SUBCOMMAND: &str = "fortran_lock";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut raw_args = env::args_os().skip(1);
    if raw_args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        let _ignored: io::Result<()> = writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        );
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = raw_args
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(fpm_lock::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
