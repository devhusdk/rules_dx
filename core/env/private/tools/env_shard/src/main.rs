//! Env shard.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: process shim, issue: 1055
use env_shard::writer;
use std::env;
use std::process;
use thiserror as _;

fn main() {
    process::exit(writer::run_process(
        &env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
