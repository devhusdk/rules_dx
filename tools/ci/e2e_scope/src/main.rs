//! Prints whether the consumer e2e job is needed for a dx events file.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = env::args_os().nth(1) else {
        drop(writeln!(
            io::stderr(),
            "usage: e2e_scope_bin <dx --output=json events file>"
        ));
        return ExitCode::from(2);
    };
    let events = match fs::read_to_string(&path) {
        Ok(events) => events,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "e2e-scope: cannot read {}: {error}",
                path.display()
            ));
            return ExitCode::FAILURE;
        }
    };
    match e2e_scope::needed(&events) {
        Ok(needed) => {
            drop(writeln!(io::stdout(), "needed={needed}"));
            ExitCode::SUCCESS
        }
        Err(message) => {
            drop(writeln!(io::stderr(), "e2e-scope: {message}"));
            ExitCode::FAILURE
        }
    }
}
