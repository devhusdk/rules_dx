use std::path::{Path, PathBuf};

use crate::resolve::QueryRunner;

pub(super) fn git_failure(what: &str, detail: &str) -> dx_error::DxError {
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

pub(super) fn git_dir_of(workspace: &Path) -> Option<PathBuf> {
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
pub(super) fn shallow_error() -> String {
    "git history is shallow: fetch full history with `git fetch --unshallow` or pass explicit scopes".to_owned()
}

#[must_use]
#[inline]
pub fn missing_base_shallow_error() -> String {
    "git history is shallow and the base branch is missing: set `fetch-depth: 0` in actions/checkout, run `git fetch origin <base>`, or pass --base".to_owned()
}

pub(super) fn diff_name_status(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    extra: &[String],
) -> Result<Vec<dx_adopt::GitChange>, dx_error::DxError> {
    let mut argv = vec![git.to_string_lossy().into_owned()];
    argv.extend(extra.iter().cloned());
    let result = runner
        .run_query(&argv, workspace)
        .map_err(|error| git_failure("diff", &error.to_string()))?;
    if result.code != Some(0i32) {
        if shallow_clone(workspace) {
            return Err(dx_error::DxError::failure(shallow_error()));
        }
        return Err(git_failure(
            "diff",
            &git_exit_detail(&result.stderr, result.code),
        ));
    }
    dx_adopt::parse_name_status_nul(&result.stdout)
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

pub(super) fn parse_untracked(
    output: &[u8],
) -> Result<Vec<dx_adopt::GitChange>, dx_error::DxError> {
    use core::str;
    let mut fields: Vec<&[u8]> = output.split(|byte| *byte == 0).collect();
    if fields.last().is_some_and(|field| field.is_empty()) {
        let _: Option<&[u8]> = fields.pop();
    }
    let mut changes = Vec::with_capacity(fields.len());
    for field in fields {
        let path = str::from_utf8(field).map_err(|error| {
            dx_error::DxError::failure(format!(
                "git path is not UTF-8 ({error}): rename the file to a UTF-8 name"
            ))
        })?;
        if path.is_empty() {
            return Err(dx_error::DxError::failure(
                "git change list has an empty path".to_owned(),
            ));
        }
        if dx_adopt::is_dx_state(path) {
            continue;
        }
        changes.push(dx_adopt::GitChange {
            path: path.to_owned(),
            from: None,
            kind: dx_adopt::ChangeKind::Added,
        });
    }
    Ok(changes)
}

#[inline]
pub fn collect_working_tree(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<Vec<dx_adopt::GitChange>, dx_error::DxError> {
    let staged = diff_name_status(
        git,
        workspace,
        runner,
        &[
            "diff".to_owned(),
            "--cached".to_owned(),
            "--relative".to_owned(),
            "--name-status".to_owned(),
            "-z".to_owned(),
        ],
    )?;
    let unstaged = diff_name_status(
        git,
        workspace,
        runner,
        &[
            "diff".to_owned(),
            "--relative".to_owned(),
            "--name-status".to_owned(),
            "-z".to_owned(),
        ],
    )?;
    let mut argv = vec![git.to_string_lossy().into_owned()];
    argv.extend(
        ["ls-files", "--others", "--exclude-standard", "-z"]
            .iter()
            .map(ToString::to_string),
    );
    let result = runner
        .run_query(&argv, workspace)
        .map_err(|error| git_failure("ls-files", &error.to_string()))?;
    if result.code != Some(0i32) {
        return Err(git_failure(
            "ls-files",
            &git_exit_detail(&result.stderr, result.code),
        ));
    }
    let untracked = parse_untracked(&result.stdout)?;
    let mut changes = staged;
    changes.extend(unstaged);
    changes.extend(untracked);
    Ok(dx_adopt::dedupe_changes(changes))
}

#[inline]
pub fn collect_range(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: &str,
    head: &str,
) -> Result<Vec<dx_adopt::GitChange>, dx_error::DxError> {
    let changes = diff_name_status(
        git,
        workspace,
        runner,
        &[
            "diff".to_owned(),
            "--relative".to_owned(),
            "--name-status".to_owned(),
            "-z".to_owned(),
            base.to_owned(),
            head.to_owned(),
        ],
    )?;
    Ok(dx_adopt::dedupe_changes(changes))
}

pub(super) fn run_git_lines(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    what: &str,
    args: &[String],
) -> Result<Vec<String>, dx_error::DxError> {
    use core::str;
    let mut command_line = vec![git.to_string_lossy().into_owned()];
    command_line.extend(args.iter().cloned());
    let result = runner
        .run_query(&command_line, workspace)
        .map_err(|error| git_failure(what, &error.to_string()))?;
    let stdout = dx_process_core::capture::git_stdout(result.code, result.stdout, result.stderr)
        .map_err(|error| match error {
            dx_process_core::capture::GitError::Exit { code, stderr, .. } => {
                git_failure(what, &git_exit_detail(&stderr, code))
            }
            other => git_failure(what, &other.to_string()),
        })?;
    let text = str::from_utf8(&stdout).map_err(|error| {
        dx_error::DxError::failure(format!(
            "git path is not UTF-8 ({error}): rename the file to a UTF-8 name"
        ))
    })?;
    let delimiter = if args.iter().any(|arg| arg == "-z") {
        '\0'
    } else {
        '\n'
    };
    Ok(text
        .split(delimiter)
        .filter(|field| !field.is_empty())
        .map(str::to_owned)
        .collect())
}

pub(super) fn repo_relative(prefix: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = prefix.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _: &str = parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

#[inline]
pub fn local_override_changes(
    git: &Path,
    workspace: &Path,
    runner: &dyn QueryRunner,
    base: &str,
) -> Result<Vec<String>, dx_error::DxError> {
    use std::fs;
    let text = fs::read_to_string(workspace.join("MODULE.bazel")).unwrap_or_default();
    let overrides: Vec<String> = dx_adopt::local_path_overrides(&text)
        .into_iter()
        .filter(|path| !Path::new(path).is_absolute())
        .map(|path| path.replace('\\', "/"))
        .filter(|path| path.split('/').any(|part| part == ".."))
        .collect();
    if overrides.is_empty() {
        return Ok(Vec::new());
    }
    let prefix = run_git_lines(
        git,
        workspace,
        runner,
        "rev-parse",
        &["rev-parse".to_owned(), "--show-prefix".to_owned()],
    )?
    .into_iter()
    .next()
    .unwrap_or_default();
    let prefix = prefix.trim_end_matches('/');
    let mut roots: Vec<(String, String)> = Vec::new();
    for path in overrides {
        let Some(root) = repo_relative(prefix, &path) else {
            continue;
        };
        let inside = prefix.is_empty() || root == prefix || root.starts_with(&format!("{prefix}/"));
        if !root.is_empty() && !inside {
            roots.push((root, path.trim_end_matches('/').to_owned()));
        }
    }
    if roots.is_empty() {
        return Ok(Vec::new());
    }
    let pathspecs: Vec<String> = roots
        .iter()
        .map(|entry| {
            let root = &entry.0;
            format!(":(top){root}")
        })
        .collect();
    let mut diff = vec![
        "diff".to_owned(),
        "--name-only".to_owned(),
        "-z".to_owned(),
        base.to_owned(),
        "--".to_owned(),
    ];
    diff.extend(pathspecs.iter().cloned());
    let mut untracked = vec![
        "ls-files".to_owned(),
        "--others".to_owned(),
        "--exclude-standard".to_owned(),
        "--full-name".to_owned(),
        "-z".to_owned(),
        "--".to_owned(),
    ];
    untracked.extend(pathspecs);
    let mut changed = run_git_lines(git, workspace, runner, "diff", &diff)?;
    changed.extend(run_git_lines(
        git, workspace, runner, "ls-files", &untracked,
    )?);
    let mut paths: Vec<String> = changed
        .iter()
        .filter_map(|file| {
            if !prefix.is_empty()
                && file
                    .strip_prefix(&format!("{prefix}/"))
                    .is_some_and(dx_adopt::is_dx_state)
            {
                return None;
            }
            roots.iter().find_map(|entry| {
                let (root, shown) = (&entry.0, &entry.1);
                file.strip_prefix(&format!("{root}/"))
                    .filter(|rest| !dx_adopt::is_dx_state(rest))
                    .map(|rest| format!("{shown}/{rest}"))
            })
        })
        .collect();
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}
