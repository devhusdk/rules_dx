#![deny(clippy::indexing_slicing, clippy::string_slice)]

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    std::process::exit(env_shard::writer::run_process(
        &std::env::args().skip(1).collect::<Vec<_>>(),
    ));
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055
