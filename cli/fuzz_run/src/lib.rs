//! Fuzz run.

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

use std::env;
use std::process;
use std::process::ExitCode;

mod run;
#[cfg(test)]
mod run_tests;

/// Main.
#[inline]
pub fn main() -> ExitCode {
    process::exit(run::main_code(
        &env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
    ))
}
