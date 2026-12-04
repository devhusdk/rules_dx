//! Crate root.

use std::env;
use std::process;
// LCOV_EXCL_START - reason: thin shim, issue: 1055
fn main() {
    process::exit(fake_format::run(&env::args().collect::<Vec<_>>()));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
