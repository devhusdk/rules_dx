//! Stand-in for the Bazel binary that Bazelisk tests run.

use std::io::{self, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    drop(writeln!(
        io::stdout(),
        "BAZEL_SH={}",
        std::env::var("BAZEL_SH").unwrap_or_default()
    ));
    for arg in std::env::args().skip(1) {
        drop(writeln!(io::stdout(), "arg={arg}"));
    }
    let code = match std::env::var("FAKE_BAZEL_EXIT").map(|code| code.parse::<u8>()) {
        Err(_) => 0,
        Ok(Ok(code)) => code,
        Ok(Err(error)) => {
            drop(writeln!(
                io::stderr(),
                "fake_bazel: FAKE_BAZEL_EXIT is not an exit code: {error}"
            ));
            2
        }
    };
    ExitCode::from(code)
}
