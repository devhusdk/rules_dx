use core::time::Duration;
use dx_error::code::ErrorCode;
use dx_process_core::capture;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, Exit, run_command_until,
};

use dx_path::state;

use super::WorktreeError;
use super::host::is_gone;

const WRITE_TIMEOUT: Duration = Duration::from_mins(30);

const READ_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Checkout {
    pub bare: bool,
    pub branch: Option<String>,
    pub detached: bool,
    pub locked: bool,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Files {
    Clean,
    Dirty,
    Ignored(Vec<String>),
}

#[derive(Debug, PartialEq, Eq)]
enum HeadRef {
    Branch(String),
    Detached,
}

#[cfg(test)]
fn isolate(command: &mut Command) {
    use std::sync::OnceLock;
    static SANDBOX: OnceLock<dx_test_scratch::TempDir> = OnceLock::new();
    let sandbox = SANDBOX.get_or_init(|| dx_test_scratch::tempdir("worktree-git"));
    let _unused2 = dx_test_git::isolate_git(command, sandbox.path());
    let scratch = sandbox.path().parent().unwrap_or_else(|| sandbox.path());
    let _ceiling = command.env("GIT_CEILING_DIRECTORIES", scratch);
}

fn command(cwd: &Path) -> Command {
    #[cfg(test)]
    dx_test_git::pin_git();
    let mut command = capture::git_isolated(cwd);
    let _unused1 = command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    #[cfg(test)]
    isolate(&mut command);
    command
}

pub(super) fn run<S>(cwd: &Path, args: &[S]) -> Result<String, WorktreeError>
where
    S: AsRef<OsStr>,
{
    let mut cmd = command(cwd);
    let _unused3 = cmd.args(args);
    capture::run_git_command(&mut cmd, WRITE_TIMEOUT)
        .map(|stdout| String::from_utf8_lossy(&stdout).into_owned())
        .map_err(|error| WorktreeError::git_failed(args, &error))
}

pub(super) fn run_until<S>(
    cwd: &Path,
    args: &[S],
    timeout: Duration,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<String, WorktreeError>
where
    S: AsRef<OsStr>,
{
    let mut cmd = command(cwd);
    let _unused4 = cmd.args(args);
    let capture = CapturePolicy::new(64 << 20u32);
    let outcome = run_command_until(
        &mut cmd,
        &capture,
        timeout,
        Descendants::Owned,
        CleanupBudget::STANDARD,
        stop,
    )
    .map_err(|error| WorktreeError::git(args, &format!("cannot start git: {error}")))?;
    match outcome {
        ChildOutcome::Finished {
            exit,
            stderr,
            stdout,
        } => {
            if exit == Exit::Code(0) {
                Ok(String::from_utf8_lossy(&stdout).into_owned())
            } else {
                Err(WorktreeError::git(
                    args,
                    String::from_utf8_lossy(&stderr).trim(),
                ))
            }
        }
        ChildOutcome::TimedOut => Err(stop().map_or_else(
            || WorktreeError::git(args, "timed out"),
            WorktreeError::stopped,
        )),
        ChildOutcome::OutputTooLarge { limit: _limit } => {
            Err(WorktreeError::git(args, "output too large"))
        }
        _ => Err(WorktreeError::git(args, "unknown outcome")),
    }
}

pub(super) fn line(cwd: &Path, args: &[&str]) -> Result<String, WorktreeError> {
    run(cwd, args).map(|text| text.trim().to_owned())
}

pub(super) fn succeeds(cwd: &Path, args: &[&str]) -> bool {
    let mut cmd = command(cwd);
    let _unused5 = cmd.args(args);
    capture::run_captured(&mut cmd, WRITE_TIMEOUT).is_ok_and(|output| output.success())
}

pub(super) fn run_with_input(
    cwd: &Path,
    args: &[&str],
    input: &[u8],
) -> Result<String, WorktreeError> {
    let mut cmd = command(cwd);
    let _unused6 = cmd.args(args);
    let output = capture::run_captured_with_input(&mut cmd, Some(input), WRITE_TIMEOUT)
        .map_err(|error| WorktreeError::git(args, &error.to_string()))?;
    if output.success() || output.code == Some(1i32) {
        return Ok(output.stdout_text());
    }
    Err(WorktreeError::git(args, &output.stderr_text()))
}

pub(super) fn parse_checkouts(text: &str) -> Vec<Checkout> {
    let mut found = Vec::new();
    let mut current: Option<Checkout> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            if let Some(done) = current.take() {
                found.push(done);
            }
            current = Some(Checkout {
                bare: false,
                branch: None,
                detached: false,
                locked: false,
                path: PathBuf::from(path),
            });
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if let Some(name) = line.strip_prefix("branch ") {
            entry.branch = Some(name.strip_prefix("refs/heads/").unwrap_or(name).to_owned());
        } else {
            match line {
                "detached" => entry.detached = true,
                "bare" => entry.bare = true,
                other if other == "locked" || other.starts_with("locked ") => entry.locked = true,
                _ => {}
            }
        }
    }
    if let Some(done) = current {
        found.push(done);
    }
    found
}

pub(super) fn checkouts(cwd: &Path) -> Result<Vec<Checkout>, WorktreeError> {
    Ok(parse_checkouts(&run(
        cwd,
        &["worktree", "list", "--porcelain"],
    )?))
}

pub(super) fn forget_worktree(main: &Path, path: &Path) {
    if is_gone(path) {
        drop(run(
            main,
            &[
                OsStr::new("worktree"),
                OsStr::new("remove"),
                OsStr::new("--force"),
                OsStr::new("--force"),
                path.as_os_str(),
            ],
        ));
    }
}

pub(super) fn common_worktree(common: &Path) -> Option<PathBuf> {
    let config_path = common.join("config");
    let text = fs::read_to_string(&config_path).ok()?;
    if !text.to_ascii_lowercase().contains("worktree") {
        return None;
    }
    let config = config_path.to_str()?;
    let value = line(
        common,
        &["config", "--file", config, "--get", "core.worktree"],
    )
    .ok()?;
    if value.is_empty() {
        return None;
    }
    Some(super::host::resolved(&common.join(value)))
}

pub(super) fn files(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<Files, WorktreeError> {
    let status = run_until(
        checkout,
        &[
            "status",
            "--porcelain",
            "--ignored",
            "--untracked-files=normal",
        ],
        READ_TIMEOUT,
        stop,
    )?;
    let mut ignored = Vec::new();
    for line in status.lines() {
        if bazel_link(checkout, line, "?? ")
            || bazel_link(checkout, line, "!! ")
            || dx_rendered(line)
        {
            continue;
        }
        let Some(entry) = line.strip_prefix("!! ") else {
            return Ok(Files::Dirty);
        };
        ignored.push(entry.to_owned());
    }
    Ok(if ignored.is_empty() {
        Files::Clean
    } else {
        Files::Ignored(ignored)
    })
}

pub(super) fn included(checkout: &Path, patterns: &Path) -> Result<Vec<String>, WorktreeError> {
    let mut from = OsString::from("--exclude-from=");
    from.push(patterns);
    let listing = run(
        checkout,
        &[
            OsStr::new("ls-files"),
            OsStr::new("--others"),
            OsStr::new("--ignored"),
            from.as_os_str(),
        ],
    )?;
    Ok(listing.lines().map(str::to_owned).collect())
}

pub(super) fn tracked(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<Vec<PathBuf>, WorktreeError> {
    let listing = run_until(checkout, &["ls-files", "-z"], READ_TIMEOUT, stop)?;
    Ok(listing
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(|name| checkout.join(name))
        .collect())
}

pub(super) fn head_committed(checkout: &Path) -> Option<u64> {
    line(checkout, &["log", "-1", "--format=%ct", "HEAD"])
        .ok()?
        .parse()
        .ok()
}

fn dx_rendered(line: &str) -> bool {
    if line.starts_with("!! ") {
        return false;
    }
    let Some(entry) = line.get(3..) else {
        return false;
    };
    let path = Path::new(entry.trim_end_matches('/'));
    !entry.contains(" -> ")
        && path.starts_with(state::DX_DIR)
        && path != Path::new(state::DX_DIR)
        && !path.starts_with(state::KEPT_DIR)
}

fn bazel_link(checkout: &Path, line: &str, prefix: &str) -> bool {
    let Some(entry) = line.strip_prefix(prefix) else {
        return false;
    };
    let name = entry.trim_end_matches('/');
    name.starts_with("bazel-")
        && fs::symlink_metadata(checkout.join(name)).is_ok_and(|meta| meta.file_type().is_symlink())
}

pub(super) fn operation_in_progress(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<bool, WorktreeError> {
    let text = run_until(
        checkout,
        &["rev-parse", "--absolute-git-dir"],
        READ_TIMEOUT,
        stop,
    )?;
    let dir = PathBuf::from(text.trim());
    Ok([
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "sequencer",
    ]
    .iter()
    .any(|name| dir.join(name).exists()))
}

pub(super) fn unpushed(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<u64, WorktreeError> {
    count_beyond(checkout, &["--remotes"], stop)
}

pub(super) fn unbranched(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<u64, WorktreeError> {
    count_beyond(checkout, &["--remotes", "--branches"], stop)
}

fn count_beyond(
    checkout: &Path,
    refs: &[&str],
    stop: &dyn Fn() -> Option<i32>,
) -> Result<u64, WorktreeError> {
    let mut args = vec!["rev-list", "--count", "HEAD", "--not"];
    args.extend_from_slice(refs);
    let text = run_until(checkout, &args, READ_TIMEOUT, stop)?;
    text.trim().parse().map_err(|error| {
        WorktreeError::git(&args, &format!("unreadable commit count {text:?}: {error}"))
    })
}

pub(super) fn remote_heads(
    repo: &Path,
    stem: &str,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<HashSet<String>, WorktreeError> {
    let exact = format!("refs/heads/{stem}");
    let suffixed = format!("refs/heads/{stem}-*");
    let text = run_until(
        repo,
        &["ls-remote", "origin", &exact, &suffixed],
        READ_TIMEOUT,
        stop,
    )?;
    Ok(text
        .lines()
        .filter_map(|row| row.split_once('\t'))
        .filter_map(|(_, name)| name.strip_prefix("refs/heads/"))
        .map(str::to_owned)
        .collect())
}

pub(super) fn current_branch(checkout: &Path) -> Option<String> {
    match head_ref(checkout) {
        Some(HeadRef::Branch(name)) => Some(name),
        Some(HeadRef::Detached) => None,
        None => line(checkout, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
            .filter(|name| !name.is_empty()),
    }
}

fn head_ref(checkout: &Path) -> Option<HeadRef> {
    let dot_git = checkout.join(".git");
    let gitdir = if dot_git.is_dir() {
        dot_git
    } else {
        let pointer = fs::read_to_string(&dot_git).ok()?;
        checkout.join(pointer.lines().next()?.strip_prefix("gitdir:")?.trim())
    };
    let text = fs::read_to_string(gitdir.join("HEAD")).ok()?;
    let content = text.trim_end();
    match content.strip_prefix("ref:") {
        Some(target) => target
            .trim()
            .strip_prefix("refs/heads/")
            .map(|name| HeadRef::Branch(name.to_owned())),
        None if content.len() >= 40 && content.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            Some(HeadRef::Detached)
        }
        None => None,
    }
}

#[derive(Debug)]
pub(super) struct Base {
    pub commit: String,
    pub name: String,
}

pub(super) fn base(repo: &Path, name: &str) -> Option<Base> {
    commit_of(repo, name).map(|commit| Base {
        commit,
        name: name.to_owned(),
    })
}

pub(super) fn default_base(repo: &Path) -> Result<Base, WorktreeError> {
    let head = line(
        repo,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
    )
    .ok();
    head.as_deref()
        .into_iter()
        .chain(["origin/main", "origin/master"])
        .find_map(|name| base(repo, name))
        .ok_or_else(|| {
            WorktreeError::refused(
                ErrorCode::NoDefaultBranch,
                "cannot find the default branch: origin/HEAD, origin/main and origin/master are all missing; pass --create=<ref>",
            )
        })
}

pub(super) fn commit_of(repo: &Path, name: &str) -> Option<String> {
    line(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ],
    )
    .ok()
}

pub(super) fn branch_behind(repo: &Path, name: &str, commit: &str) -> bool {
    commit_of(repo, &format!("refs/heads/{name}"))
        .is_some_and(|tip| tip != commit && is_ancestor(repo, &tip, commit))
}

pub(super) fn branch_exists(repo: &Path, branch: &str) -> bool {
    succeeds(
        repo,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
}

pub(super) fn lock_digest(repo: &Path, reference: &str) -> Option<String> {
    line(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{reference}:MODULE.bazel.lock"),
        ],
    )
    .ok()
    .filter(|id| !id.is_empty())
}

pub(super) fn admin_dir(checkout: &Path) -> Option<PathBuf> {
    if let Ok(text) = fs::read_to_string(checkout.join(".git"))
        && let Some(target) = text
            .lines()
            .next()
            .and_then(|first| first.strip_prefix("gitdir:"))
    {
        let dir = checkout.join(target.trim());
        if dir.join("HEAD").is_file() {
            return Some(dir);
        }
    }
    line(checkout, &["rev-parse", "--absolute-git-dir"])
        .ok()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

pub(super) fn is_ancestor(repo: &Path, rev: &str, base: &str) -> bool {
    succeeds(repo, &["merge-base", "--is-ancestor", rev, base])
}

pub(super) fn tracks_own_remote(repo: &Path, branch: &str) -> bool {
    line(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream)",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_ok_and(|text| text == format!("refs/remotes/origin/{branch}"))
}

pub(super) fn upstream_gone(repo: &Path, branch: &str) -> bool {
    line(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream:track)",
            &format!("refs/heads/{branch}"),
        ],
    )
    .is_ok_and(|text| text == "[gone]")
}
