//! Lock.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use std::env;
use std::process;

const SUBCOMMAND: &str = "ocaml_lock";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|arg| arg != SUBCOMMAND) {
        eprintln!("{SUBCOMMAND}: the first argument must be {SUBCOMMAND}");
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(opam_lock::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
