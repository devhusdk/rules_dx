//! The fuzz runner behind the generated `<name>_run` targets.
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

mod run;
#[cfg(test)]
mod run_tests;

use std::env;
use std::process;

/// Runs the fuzz runner on the process arguments and exits with its code.
#[inline]
#[must_use]
pub fn main() -> process::ExitCode {
    process::exit(run::main_code(
        &env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
    ))
}
