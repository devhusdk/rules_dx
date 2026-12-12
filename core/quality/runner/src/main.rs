#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_runner_live::run_cli;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 1055
fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(run_cli(&args));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
