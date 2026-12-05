//! The lock crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;
const EXIT_USAGE: i32 = 2;
const SUBCOMMAND: &str = "lua_lock";

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        eprintln!("{SUBCOMMAND}: the first argument must be {SUBCOMMAND}");
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(lua_lock::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
