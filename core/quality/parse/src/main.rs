#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_runner::split;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 15841
fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(quality_worker::main_with(
        "quality_parse",
        split::parse_args,
        &args,
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 15841
