use std::path::Path;

use dx_source_stamp::git::git_dir_of;

use crate::resolve::{QueryResult, QueryRunner};

const NO_ANSWER_EXIT: i32 = 1;

fn git_failure(what: &str, detail: &str) -> dx_error::DxError {
    dx_error::DxError::infra(format!("git {what} failed: {detail}"))
}

#[must_use]
#[inline]
pub fn git_exit_detail(stderr: &[u8], code: Option<i32>) -> String {
    let text = String::from_utf8_lossy(stderr);
    let cause = text
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("fatal:") || line.starts_with("error:"));
    let line = match cause {
        Some(line) => dx_output::first_diagnostic_line(line.as_bytes(), 200, "no Git diagnostic"),
        None => dx_output::first_diagnostic_line(stderr, 200, "no Git diagnostic"),
    };
    match code {
        Some(code) => format!("{line} (exit {code})"),
        None => format!("{line} (ended by a signal)"),
    }
}

#[must_use]
#[inline]
pub fn shallow_clone(workspace: &Path) -> bool {
    use std::fs;
    let Some(git_dir) = git_dir_of(workspace) else {
        return false;
    };
    if git_dir.join("shallow").is_file() {
        return true;
    }
    let Ok(commondir) = fs::read_to_string(git_dir.join("commondir")) else {
        return false;
    };
    git_dir.join(commondir.trim()).join("shallow").is_file()
}

#[must_use]
fn shallow_error() -> String {
    "git history is shallow: fetch full history with `git fetch --unshallow`".to_owned()
}

#[must_use]
#[inline]
pub fn missing_base_shallow_error() -> String {
    "git history is shallow and the base branch is missing: set `fetch-depth: 0` in actions/checkout, or run `git fetch origin <base>`".to_owned()
}

fn run_git(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    verb: &str,
    options: &[&str],
) -> Result<QueryResult, dx_error::DxError> {
    let mut argv = vec![git.to_string_lossy().into_owned(), verb.to_owned()];
    argv.extend(options.iter().map(ToString::to_string));
    runner
        .run_query(&argv, workspace)
        .map_err(|error| git_failure(verb, &error.to_string()))
}

#[inline]
pub fn commit_of(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    name: &str,
) -> Result<String, dx_error::DxError> {
    let spec = format!("{name}^{{commit}}");
    let args = ["--verify", "--quiet", &spec];
    let result = run_git(git, workspace, runner, "rev-parse", &args)?;
    if !matches!(result.code, Some(0i32 | NO_ANSWER_EXIT)) {
        return Err(git_failure(
            "rev-parse",
            &git_exit_detail(&result.stderr, result.code),
        ));
    }
    let text = String::from_utf8_lossy(&result.stdout);
    let commit = text.trim();
    if !commit.is_empty() && commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(commit.to_owned());
    }
    if shallow_clone(workspace) {
        return Err(dx_error::DxError::failure(missing_base_shallow_error()));
    }
    Err(dx_error::DxError::usage(format!(
        "{name:?} does not name a commit; pass a branch, tag or commit that exists"
    )))
}

#[inline]
pub fn merge_base(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    first: &str,
    second: &str,
) -> Result<String, dx_error::DxError> {
    use core::str;
    let result = run_git(git, workspace, runner, "merge-base", &[first, second])?;
    if result.code != Some(0i32) {
        if shallow_clone(workspace) {
            return Err(dx_error::DxError::failure(shallow_error()));
        }
        if result.code == Some(NO_ANSWER_EXIT) {
            return Err(dx_error::DxError::usage(format!(
                "{first} and {second} share no history"
            )));
        }
        return Err(git_failure(
            "merge-base",
            &git_exit_detail(&result.stderr, result.code),
        ));
    }
    let text = str::from_utf8(&result.stdout)
        .map_err(|error| git_failure("merge-base", &format!("output is not UTF-8: {error}")))?;
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let base = lines
        .next()
        .ok_or_else(|| git_failure("merge-base", "output names no base commit"))?;
    if lines.next().is_some() {
        return Err(git_failure(
            "merge-base",
            "output names more than one base commit",
        ));
    }
    Ok(base.to_owned())
}

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
