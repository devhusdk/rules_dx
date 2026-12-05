//! Crate root.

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

use dx_error::stdio;
use std::env;
use std::ffi::OsString;
use std::process;
use std::process::ExitCode;

mod run;
#[cfg(test)]
mod run_tests;

/// Main.
#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match run::run(&args, &|name| env::var_os(name)) {
        Ok(code) => process::exit(code),
        Err(error) => {
            stdio::eprint_line(format_args!("hpc_coverage: {error}"));
            process::exit(1);
        }
    }
}
