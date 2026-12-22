use std::io::{self, Write as _};
#[cfg(unix)]
use std::os::unix::net::UnixListener;
use std::process::{self, ExitCode};

pub(crate) fn run(name: &str) -> Option<Result<ExitCode, io::Error>> {
    match name {
        "abort" => process::abort(),
        #[cfg(unix)]
        "bind-socket" => Some(UnixListener::bind("sock").map(|_bound| ExitCode::SUCCESS)),
        "partial-fail" => Some(partial_fail()),
        "fail" => Some(Ok(ExitCode::FAILURE)),
        _ => None,
    }
}

fn partial_fail() -> Result<ExitCode, io::Error> {
    writeln!(io::stdout(), "partial")?;
    Ok(ExitCode::FAILURE)
}
