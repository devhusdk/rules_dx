//! Crate root.

use std::process;
fn main() {
    process::exit(fixture_upstream_rust::upstream_answer() - 42);
}
