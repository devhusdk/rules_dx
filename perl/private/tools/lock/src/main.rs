//! The `perl_lock` subcommand entry point.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::io::{self, Write as _};
use std::{env, process};

const SUBCOMMAND: &str = "perl_lock";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        writeln!(
            io::stderr(),
            "{SUBCOMMAND}: the first argument must be {SUBCOMMAND}"
        )
        .unwrap_or_default();
        process::exit(EXIT_USAGE);
    }
    let forwarded: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(perl_lock::run_process(&forwarded));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
