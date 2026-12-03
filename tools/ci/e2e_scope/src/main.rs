#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: e2e_scope_bin <dx --output=json events file>");
        return ExitCode::from(2);
    };
    let events = match std::fs::read_to_string(&path) {
        Ok(events) => events,
        Err(error) => {
            eprintln!("e2e-scope: cannot read {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };
    match e2e_scope::needed(&events) {
        Ok(needed) => {
            println!("needed={needed}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("e2e-scope: {message}");
            ExitCode::FAILURE
        }
    }
}
