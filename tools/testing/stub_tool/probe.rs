use std::io::{self, Write as _};
use std::process::ExitCode;

pub(crate) fn run(name: &str) -> Option<Result<ExitCode, io::Error>> {
    match name {
        "partial-fail" => Some(partial_fail()),
        "fail" => Some(Ok(ExitCode::FAILURE)),
        _ => None,
    }
}

fn partial_fail() -> Result<ExitCode, io::Error> {
    writeln!(io::stdout(), "partial")?;
    Ok(ExitCode::FAILURE)
}
