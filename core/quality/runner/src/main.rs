//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_runner::entry;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 1055
fn main() {
    process::exit(entry::run_cli(&env::args().skip(1).collect::<Vec<_>>()));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
