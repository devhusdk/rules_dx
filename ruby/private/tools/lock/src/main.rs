//! The `ruby_lock` subcommand binary.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::io::{self, Write as _};
use std::process;

const SUBCOMMAND: &str = "ruby_lock";
const EXIT_USAGE: i32 = 2_i32;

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
    let words: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(ruby_lock::run_process(&words));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
