//! Crate root.
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(rel) = env::args().nth(1) else {
        writeln!(
            io::stderr().lock(),
            "usage: suite_membership_check PROBLEMS_FILE"
        )
        .unwrap_or_default();
        return ExitCode::FAILURE;
    };
    let text = dx_testing::path_text(&dx_testing::resolve_runfiles(&rel));
    let problems = match fs::read_to_string(&text) {
        Ok(problems) => problems,
        Err(error) => {
            writeln!(io::stderr().lock(), "read {text}: {error}").unwrap_or_default();
            return ExitCode::FAILURE;
        }
    };
    if problems.lines().any(|line| !line.trim().is_empty()) {
        write!(io::stderr().lock(), "{problems}").unwrap_or_default();
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
