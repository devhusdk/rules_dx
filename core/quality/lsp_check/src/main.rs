//! The `lsp_check` binary: runs a language server over files and prints its diagnostics.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 6553
fn main() {
    process::exit(lsp_check::entry::run_process(
        &env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 6553
