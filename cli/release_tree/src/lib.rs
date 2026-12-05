//! Builds release directory trees.
#![deny(
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]

use dx_error::stdio::eprint_line;

mod tree;
#[cfg(test)]
mod tree_tests;

/// Runs the release tree steps and returns the process exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    match tree::run(args) {
        Ok(()) => 0,
        Err(error) => {
            eprint_line(format_args!("release_tree: {error}"));
            1
        }
    }
}
