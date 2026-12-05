//! Process shim for the env shard writer.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process::ExitCode;
use thiserror as _;

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = env_shard::writer::run_process(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
