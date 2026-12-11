#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_deploy_tools::Env;
use std::env;
use std::io::{self, Write as _};
use std::process;

// LCOV_EXCL_START - reason: thin shim, issue: 1055
fn run(argv: &[String], env: Env) -> i32 {
    let parsed = match dx_install_tools::parse_args(argv) {
        Ok(parsed) => parsed,
        Err(error) => {
            if error.0.starts_with("usage:") {
                drop(writeln!(io::stdout().lock(), "{error}"));
                return 0;
            }
            drop(writeln!(io::stderr().lock(), "{error}"));
            return 1;
        }
    };
    match dx_install_tools::verify(&parsed, &dx_install_tools::SystemVerifier::new(env)) {
        Ok(text) => {
            drop(write!(io::stdout().lock(), "{text}"));
            0
        }
        Err(diagnostic) => {
            drop(writeln!(io::stderr().lock(), "{diagnostic}"));
            1
        }
    }
}

fn main() {
    process::exit(run(&env::args().collect::<Vec<_>>(), Env::process()));
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 1055
