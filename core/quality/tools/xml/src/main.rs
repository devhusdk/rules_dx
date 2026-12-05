//! The xml crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin shim, issue: 2321
use quality_xml_check as xml_check;
use std::env;
use std::process;
fn main() {
    process::exit(xml_check::run_process(
        &env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 2321
