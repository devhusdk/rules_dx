#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process::ExitCode;
use thiserror as _;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = env_shard::writer::run_process(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
