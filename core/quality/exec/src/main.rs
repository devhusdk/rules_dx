//! The `quality_exec` binary: runs a quality plan and writes what each tool printed.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 15841
fn main() {
    process::exit(quality_exec::run_cli(
        &env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 15841
