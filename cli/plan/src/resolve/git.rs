use std::path::{Path, PathBuf};

use crate::resolve::QueryRunner;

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

pub(crate) fn common_git_dir(workspace: &Path) -> Option<PathBuf> {
    use std::fs;
    let git_dir = git_dir_of(workspace)?;
    match fs::read_to_string(git_dir.join("commondir")) {
        Ok(common) => Some(git_dir.join(common.trim())),
        Err(_) => Some(git_dir),
    }
}

fn git_dir_of(workspace: &Path) -> Option<PathBuf> {
    use std::fs;
    let dot_git = workspace.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let pointer = fs::read_to_string(&dot_git).ok()?;
    let gitdir = pointer.strip_prefix("gitdir: ")?.trim();
    let gitdir_path = Path::new(gitdir);
    if gitdir_path.is_absolute() {
        return Some(gitdir_path.to_path_buf());
    }
    Some(workspace.join(gitdir_path))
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
    "git history is shallow: fetch full history with `git fetch --unshallow` or pass explicit scopes".to_owned()
}

#[must_use]
#[inline]
pub fn missing_base_shallow_error() -> String {
    "git history is shallow and the base branch is missing: set `fetch-depth: 0` in actions/checkout, or run `git fetch origin <base>`".to_owned()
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
    let mut argv = vec![git.to_string_lossy().into_owned()];
    argv.extend(
        ["merge-base", first, second]
            .iter()
            .map(ToString::to_string),
    );
    let result = runner
        .run_query(&argv, workspace)
        .map_err(|error| git_failure("merge-base", &error.to_string()))?;
    if result.code != Some(0i32) {
        if shallow_clone(workspace) {
            return Err(dx_error::DxError::failure(shallow_error()));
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
