#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: thin argv0 tool shim, issue: 6517, policy: docs/cli/commands/build-test-coverage.md
fn main() {
    let mut args = std::env::args_os();
    let argv0 = args.next().unwrap_or_default();
    std::process::exit(ghc_musl::run_tool(&argv0, args.collect()));
}
// LCOV_EXCL_STOP - reason: end thin argv0 tool shim, issue: 6517, policy: docs/cli/commands/build-test-coverage.md
