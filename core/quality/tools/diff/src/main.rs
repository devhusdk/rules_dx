//! The `buf_diff` subcommand shim around `unified_diff`.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
use std::env;
use std::process;

use std::env;
use std::io::{self, Write as _};
use std::process;

const SUBCOMMAND: &str = "buf_diff";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        drop(writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        ));
        process::exit(EXIT_USAGE);
    }
    process::exit(unified_diff::run_process(&args.collect::<Vec<_>>()));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
