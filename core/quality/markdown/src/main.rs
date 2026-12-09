#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin shim, issue: 1055
use clap as _;
use dx_output as _;
use pulldown_cmark as _;
use quality_markdown::entry;
use serde as _;
use std::env;
use std::process;
use thiserror as _;
use tracing as _;
use unicode_properties as _;

fn main() {
    let args: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    process::exit(entry::run_process(&args));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
