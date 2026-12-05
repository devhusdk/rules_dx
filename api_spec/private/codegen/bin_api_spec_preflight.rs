//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use api_spec_codegen::preflight;
use std::env;
use std::process;
const SUBCOMMAND: &str = "api_spec_preflight";
const EXIT_USAGE: i32 = 2;

// LCOV_EXCL_START - reason: thin subcommand shim, issue: 6517
fn main() {
    let mut rest = env::args_os().skip(1);
    if rest.next().is_none_or(|arg| arg != SUBCOMMAND) {
        eprintln!("{SUBCOMMAND}: the first argument must be {SUBCOMMAND}");
        process::exit(EXIT_USAGE);
    }
    let args: Vec<String> = rest.map(|arg| arg.to_string_lossy().into_owned()).collect();
    process::exit(preflight::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin subcommand shim, issue: 6517
