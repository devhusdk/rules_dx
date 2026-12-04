//! The xml crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin shim, issue: 2321
fn main() {
    std::process::exit(quality_adapter::xml_check::run_process(
        &std::env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 2321
