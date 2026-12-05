//! Quality.
use std::process;

fn main() {
    process::exit(i32::from(fixture_upstream_rust::upstream_answer() != 42i32));
}
