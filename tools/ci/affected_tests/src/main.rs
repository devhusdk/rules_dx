use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            drop(writeln!(io::stderr(), "dx-ci: {message}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    if let Some(dir) = env::var_os("BUILD_WORKSPACE_DIRECTORY") {
        env::set_current_dir(&dir)
            .map_err(|error| format!("cannot enter {}: {error}", dir.display()))?;
    }
    let base = env::args()
        .nth(1)
        .unwrap_or_else(|| "origin/main".to_owned());
    let (affected, changed) = affected_tests::since(&base)?;
    let mut stdout = io::stdout().lock();
    for test in &affected.tests {
        writeln!(stdout, "{test}").map_err(|error| format!("write the tests: {error}"))?;
    }
    let mut stderr = io::stderr().lock();
    for path in &affected.unfollowed {
        drop(writeln!(
            stderr,
            "dx-ci: no target shows what {path} affects; add the tests of its language or folder"
        ));
    }
    drop(writeln!(
        stderr,
        "dx-ci: {} tests use the {changed} files changed since {base}",
        affected.tests.len(),
    ));
    Ok(())
}
