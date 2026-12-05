#![deny(clippy::indexing_slicing, clippy::string_slice)]
//! Prints a data file resolved through the runfiles library.

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

use runfiles::{Runfiles, rlocation};

fn main() -> ExitCode {
    match read_data() {
        Ok(text) => {
            if write!(io::stdout(), "{text}").is_err() {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            ExitCode::FAILURE
        }
    }
}

fn read_data() -> Result<String, String> {
    let runfiles = Runfiles::create().map_err(|err| format!("runfiles: {err}"))?;
    let name = env::args().nth(1).ok_or("data path argument missing")?;
    let path =
        rlocation!(runfiles, &name).ok_or_else(|| format!("data file {name} must resolve"))?;
    fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", path.display()))
}
