#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

mod launch;
#[cfg(test)]
mod launch_tests;

use std::process::exit;

fn main() {
    match launch::run_from_env() {
        Ok(code) => exit(code),
        Err(error) => {
            dx_error::stdio::eprint_line(format_args!("exec_launcher: {error}"));
            exit(1);
        }
    }
}
