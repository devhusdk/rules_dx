//! The `quality_parse` tool: the parse half of a split quality shard, as a persistent worker or one run.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_runner::split;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 15841
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    process::exit(quality_worker::main_with(
        "quality_parse",
        split::parse_args,
        &args,
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 15841
