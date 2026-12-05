//! Process shim for the deploy tool.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::process;

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    process::exit(dx_deploy_tools::deploy_tool_main(
        &env::args().collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
