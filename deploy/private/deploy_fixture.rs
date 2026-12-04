//! Prints the name this fixture binary was invoked as.

use std::env;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arg0 = env::args_os().next().unwrap_or_default();
    let name = Path::new(&arg0)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match writeln!(io::stdout(), "{name}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "deploy fixture: {error}");
            ExitCode::FAILURE
        }
    }
}
