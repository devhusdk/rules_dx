//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;
// LCOV_EXCL_START - reason: thin argv0 tool shim, issue: 6517
fn main() {
    let mut args = env::args_os();
    let argv0 = args.next().unwrap_or_default();
    process::exit(ghc_musl::run_tool(&argv0, args.collect()));
}
// LCOV_EXCL_STOP - reason: end thin argv0 tool shim, issue: 6517
