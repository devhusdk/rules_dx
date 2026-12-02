#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    std::process::exit(dx_release_tools::release_deploy_tool_main(
        &std::env::args().collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
