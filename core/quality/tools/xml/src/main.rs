//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_adapter::xml_check;
use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 2321
fn main() {
    process::exit(xml_check::run_process(
        &env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 2321
