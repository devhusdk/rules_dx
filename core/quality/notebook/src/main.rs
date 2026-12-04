#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin shim, issue: 2321
use serde_json as _;

fn main() {
    std::process::exit(quality_notebook::entry::run_process(
        &std::env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 2321
