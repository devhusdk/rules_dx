//! Prints the query for the lint tests the all-hosts clippy job runs: every one, or with a dx events file those that lint an affected target.

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    let events = match env::args_os().nth(1) {
        None => None,
        Some(path) => match fs::read_to_string(&path) {
            Ok(events) => Some(events),
            Err(error) => {
                drop(writeln!(
                    io::stderr(),
                    "lint-scope: cannot read {}: {error}",
                    path.display()
                ));
                return ExitCode::FAILURE;
            }
        },
    };
    match e2e_scope::lint_query(events.as_deref()) {
        Ok(query) => {
            if let Some(text) = query {
                drop(writeln!(io::stdout(), "{text}"));
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            drop(writeln!(io::stderr(), "lint-scope: {message}"));
            ExitCode::FAILURE
        }
    }
}
