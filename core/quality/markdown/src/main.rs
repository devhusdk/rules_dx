#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin shim, issue: 1055
use clap as _;
use dx_output as _;
use pulldown_cmark as _;
use serde as _;
use thiserror as _;
use tracing as _;
use unicode_properties as _;

fn main() {
    std::process::exit(quality_markdown::entry::run_process(
        &std::env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
