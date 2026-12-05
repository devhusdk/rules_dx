#![deny(clippy::indexing_slicing, clippy::string_slice)]
//! Release deploy tool entry point.

use std::env;
use std::process;

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    process::exit(dx_release_tools::release_deploy_tool_main(
        &env::args().collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
