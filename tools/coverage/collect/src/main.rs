//! The `collect_native` entry point.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 9370
fn main() {
    process::exit(collect_native::run_process(env::args().skip(1).collect()));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 9370
