//! Runs a tool described by a launch descriptor.
#![deny(
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::string_slice
)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::process::exit;

/// Parses launch descriptors and runs the tool they describe.
mod launch;
/// Tests for the launch module.
#[cfg(test)]
mod launch_tests;

/// Runs the launcher and exits with the tool's status.
fn main() {
    match launch::run_from_env() {
        Ok(code) => exit(code),
        Err(error) => {
            dx_error::stdio::eprint_line(format_args!("exec_launcher: {error}"));
            exit(1);
        }
    }
}
