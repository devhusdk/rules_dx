//! Command-line entry point of the codegen shard writer.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use codegen_shard::writer::run_os_process;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    process::exit(run_os_process(&env::args_os().skip(1).collect::<Vec<_>>()));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
