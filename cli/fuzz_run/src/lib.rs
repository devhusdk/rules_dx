#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

mod run;
#[cfg(test)]
mod run_tests;

use std::env;
use std::process;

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
