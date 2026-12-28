use core::time::Duration;
use std::env;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{Command, ExitCode};

use dx_process_core::capture::{run_checked, run_git};

const QUERY_TIMEOUT: Duration = Duration::from_mins(30);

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
    let (present, deleted): (Vec<String>, Vec<String>) = changed_files(&base)?
        .into_iter()
        .partition(|path| Path::new(path).symlink_metadata().is_ok());
    let query = run_checked(
        Command::new("bazel").args(affected_tests::QUERY),
        QUERY_TIMEOUT,
    )
    .map_err(|error| error.to_string())?;
    let affected = affected_tests::select(&query.stdout_text(), &present, &deleted)?;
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
        "dx-ci: {} tests use the {} files changed since {base}",
        affected.tests.len(),
        present.len().saturating_add(deleted.len())
    ));
    Ok(())
}

fn changed_files(base: &str) -> Result<Vec<String>, String> {
    let merge_base = git(&["merge-base", base, "HEAD"])?;
    let mut files = lines(&git(&[
        "diff",
        "--name-only",
        "--no-renames",
        "-z",
        merge_base.trim(),
    ])?);
    files.extend(lines(&git(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
    ])?));
    Ok(files)
}

fn git(args: &[&str]) -> Result<String, String> {
    let stdout = run_git(Path::new("."), args).map_err(|error| error.to_string())?;
    String::from_utf8(stdout).map_err(|error| format!("git {}: {error}", args.join(" ")))
}

fn lines(text: &str) -> Vec<String> {
    text.split_terminator('\0').map(str::to_owned).collect()
}
