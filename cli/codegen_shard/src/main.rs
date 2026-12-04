//! Entry point for the codegen shard writer.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use codegen_shard::writer;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    process::exit(writer::run_os_process(
        &env::args_os().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
