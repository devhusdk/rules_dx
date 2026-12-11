#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod opa;
#[cfg(test)]
mod opa_tests;

use std::io::{self, Write as _};
use std::process::ExitCode;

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
