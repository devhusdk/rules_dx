//! Launches `opa test` over staged Rego files.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::io::{self, Write as _};
use std::process::ExitCode;

mod opa;
#[cfg(test)]
mod opa_tests;

/// Runs `opa test` and returns its exit code.
#[inline]
#[must_use]
pub fn main() -> ExitCode {
    match opa::run_from_env() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            drop(writeln!(io::stderr(), "rego_test: {error}"));
            ExitCode::FAILURE
        }
    }
}
