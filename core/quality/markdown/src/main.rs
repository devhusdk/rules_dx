//! Command that checks markdown files for the quality runner.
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
    process::exit(entry::run_process(&env::args().skip(1).collect::<Vec<_>>()));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
