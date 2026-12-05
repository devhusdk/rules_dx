//! Builds release directory trees.

mod tree;
#[cfg(test)]
mod tree_tests;

use dx_error::stdio::eprint_line;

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
