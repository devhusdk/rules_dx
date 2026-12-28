use core::time::Duration;
use dx_atomic_fs::path_io;
use dx_error::code::ErrorCode;
use dx_process_core::capture;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::fs::File;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, Exit, run_command_until,
};

use dx_path::{path_from_bytes, state};

use super::WorktreeError;
use super::host::{is_gone, same_path};
use super::index;

const WRITE_TIMEOUT: Duration = Duration::from_mins(30);

const READ_TIMEOUT: Duration = Duration::from_secs(120);

const LOCKED_FILE: &str = "locked";
const LOCKFILE: &str = "MODULE.bazel.lock";
const REMOTES: &str = "refs/remotes/";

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
    output_until(cwd, args, timeout, stop)
        .map(|stdout| String::from_utf8_lossy(&stdout).into_owned())
}

fn output_until<S>(
    cwd: &Path,
    args: &[S],
    timeout: Duration,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<Vec<u8>, WorktreeError>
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
                Ok(stdout)
            } else {
                Err(WorktreeError::git(
                    args,
                    String::from_utf8_lossy(&stderr).trim(),
                ))
            }
        }
        ChildOutcome::TimedOut {
            stderr: _stderr,
            stdout: _stdout,
        } => Err(stop().map_or_else(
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

pub(super) fn detach_head(checkout: &Path) -> Result<(), WorktreeError> {
    let commit = line(checkout, &["rev-parse", "--verify", "HEAD"])?;
    let _moved = run(checkout, &["update-ref", "--no-deref", "HEAD", &commit])?;
    Ok(())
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

pub(super) fn remove_worktree(main: &Path, path: &Path) -> bool {
    run(
        main,
        &[
            OsStr::new("worktree"),
            OsStr::new("remove"),
            OsStr::new("--force"),
            OsStr::new("--force"),
            path.as_os_str(),
        ],
    )
    .is_ok()
}

pub(super) fn forget_worktree(main: &Path, path: &Path) {
    if is_gone(path) {
        let _removed = remove_worktree(main, path);
    }
}

pub(super) fn registered(main: &Path, checkout: &Path) -> Result<Option<PathBuf>, WorktreeError> {
    let common = line(
        main,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let entries = match fs::read_dir(Path::new(&common).join("worktrees")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        listed => listed?,
    };
    for listed in entries {
        let admin = listed?.path();
        let Some(pointer) = path_io::read_if_exists(&admin.join("gitdir"))? else {
            continue;
        };
        let dot_git = listed_path(&["worktree", "list"], pointer.trim_ascii_end())?;
        if admin
            .join(dot_git)
            .parent()
            .is_some_and(|dir| same_path(dir, checkout))
        {
            return Ok(Some(admin));
        }
    }
    Ok(None)
}

pub(super) fn holds_work(
    admin: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<bool, WorktreeError> {
    if has_operation(admin) || !submodules_pushed(admin, stop)? {
        return Ok(true);
    }
    let mut unreachable = WITHOUT_CHECKOUT.to_vec();
    unreachable.extend([
        "rev-list",
        "--count",
        "HEAD",
        "--not",
        "--branches",
        "--tags",
        "--remotes",
        "--",
    ]);
    if count(admin, &unreachable, stop)? > 0 {
        return Ok(true);
    }
    let mut staged = WITHOUT_CHECKOUT.to_vec();
    staged.extend(["diff-index", "--cached", "--name-only", "HEAD", "--"]);
    for repo in submodule_repositories(admin)?
        .iter()
        .map(PathBuf::as_path)
        .chain([admin])
    {
        if !output_until(repo, &staged, READ_TIMEOUT, stop)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn lock_worktree(checkout: &Path, reason: &str) {
    if let Some(dir) = git_dir(checkout)
        && let Ok(mut file) = File::create_new(dir.join(LOCKED_FILE))
    {
        drop(file.write_all(format!("{reason}\n").as_bytes()));
    }
}

pub(super) fn unlock_worktree(checkout: &Path) {
    if let Some(dir) = git_dir(checkout) {
        drop(fs::remove_file(dir.join(LOCKED_FILE)));
    }
}

pub(super) fn common_worktree(common: &Path) -> Option<PathBuf> {
    let config_path = common.join("config");
    let text = path_io::read_to_string(&config_path).ok()?;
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
            "-z",
            "--ignored",
            "--untracked-files=normal",
            // Why: a submodule can be configured to hide its edits and commits.
            "--ignore-submodules=none",
        ],
        READ_TIMEOUT,
        stop,
    )?;
    let mut ignored = Vec::new();
    for line in status.split('\0').filter(|line| !line.is_empty()) {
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
            OsStr::new("-z"),
            OsStr::new("--others"),
            OsStr::new("--ignored"),
            from.as_os_str(),
        ],
    )?;
    Ok(listing
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect())
}

pub(super) fn tracked(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<Vec<PathBuf>, WorktreeError> {
    let args = ["ls-files", "-z"];
    output_until(checkout, &args, READ_TIMEOUT, stop)?
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| listed_path(&args, name).map(|path| checkout.join(path)))
        .collect()
}

fn listed_path(args: &[&str], name: &[u8]) -> Result<PathBuf, WorktreeError> {
    path_from_bytes(name.to_vec())
        .ok_or_else(|| WorktreeError::git(args, "a file name that is not UTF-8"))
}

#[derive(Debug, Default)]
pub(super) struct HiddenFromStatus {
    pub files: Vec<PathBuf>,
    pub submodules: Vec<PathBuf>,
}

pub(super) fn hidden_from_status(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<HiddenFromStatus, WorktreeError> {
    let mut found = HiddenFromStatus::default();
    // Why: this saves the `ls-files` start in the many checkouts that have no such entry.
    if git_dir(checkout)
        .and_then(|dir| path_io::read(&dir.join("index")).ok())
        .is_some_and(|bytes| index::git_status_shows_every_change(&bytes))
    {
        return Ok(found);
    }
    let args = ["ls-files", "-z", "-v", "--stage"];
    for entry in output_until(checkout, &args, READ_TIMEOUT, stop)?.split(|byte| *byte == 0) {
        let mut parts = entry.splitn(2, |byte| *byte == b'\t');
        let (Some(info), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let mut fields = info.split(|byte| *byte == b' ');
        let tag = fields.next().unwrap_or_default();
        let assume_unchanged = tag.first().is_some_and(u8::is_ascii_lowercase);
        if fields.next().is_some_and(|mode| mode == b"160000") {
            found.submodules.push(listed_path(&args, name)?);
        } else if assume_unchanged || tag == b"S" {
            found.files.push(listed_path(&args, name)?);
        }
    }
    Ok(found)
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
    let (Some(codes), Some(entry)) = (line.get(..2), line.get(3..)) else {
        return false;
    };
    let path = Path::new(entry.trim_end_matches('/'));
    !codes.contains(['R', 'C'])
        && path.starts_with(state::DX_DIR)
        && path != Path::new(state::DX_DIR)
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
    let dir = match git_dir(checkout) {
        Some(dir) => dir,
        None => PathBuf::from(
            run_until(
                checkout,
                &["rev-parse", "--absolute-git-dir"],
                READ_TIMEOUT,
                stop,
            )?
            .trim(),
        ),
    };
    Ok(has_operation(&dir))
}

pub(super) fn head_index_and_operation(
    checkout: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<[Vec<u8>; 3], WorktreeError> {
    let ask = |args: &[&str]| output_until(checkout, args, READ_TIMEOUT, stop);
    Ok([
        ask(&["rev-parse", "--verify", "HEAD"])?,
        ask(&["ls-files", "-z", "--stage"])?,
        vec![u8::from(operation_in_progress(checkout, stop)?)],
    ])
}

fn has_operation(git_dir: &Path) -> bool {
    [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "sequencer",
    ]
    .iter()
    .any(|name| git_dir.join(name).exists())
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
    count(checkout, &args, stop)
}

fn count(repo: &Path, args: &[&str], stop: &dyn Fn() -> Option<i32>) -> Result<u64, WorktreeError> {
    let text = run_until(repo, args, READ_TIMEOUT, stop)?;
    text.trim().parse().map_err(|error| {
        WorktreeError::git(args, &format!("unreadable commit count {text:?}: {error}"))
    })
}

pub(super) fn submodules_pushed(
    git_dir: &Path,
    stop: &dyn Fn() -> Option<i32>,
) -> Result<bool, WorktreeError> {
    for repo in submodule_repositories(git_dir)? {
        let mut left = beyond_remotes(&repo, &[], stop)?;
        if left > 0 && fetched_from_origin(&repo, stop)? {
            left = beyond_remotes(&repo, &["FETCH_HEAD"], stop)?;
        }
        if left > 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

const WITHOUT_CHECKOUT: [&str; 2] = ["--git-dir=.", "--work-tree=."];

fn beyond_remotes(
    repo: &Path,
    pushed: &[&str],
    stop: &dyn Fn() -> Option<i32>,
) -> Result<u64, WorktreeError> {
    let mut args = WITHOUT_CHECKOUT.to_vec();
    args.extend(["rev-list", "--count", "--all", "--not", "--remotes"]);
    args.extend_from_slice(pushed);
    args.push("--");
    count(repo, &args, stop)
}

fn submodule_repositories(git_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut open = vec![git_dir.join("modules")];
    while let Some(dir) = open.pop() {
        let children = match fs::read_dir(&dir) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            listed => listed?,
        };
        for listed in children {
            let child = listed?;
            if !child.file_type()?.is_dir() {
                continue;
            }
            let path = child.path();
            if path.join("HEAD").is_file() {
                open.push(path.join("modules"));
                found.push(path);
            } else {
                open.push(path);
            }
        }
    }
    Ok(found)
}

fn fetched_from_origin(repo: &Path, stop: &dyn Fn() -> Option<i32>) -> Result<bool, WorktreeError> {
    let Some(bytes) = path_io::read_if_exists(&repo.join("FETCH_HEAD"))? else {
        return Ok(false);
    };
    let fetched = String::from_utf8_lossy(&bytes);
    let mut args = WITHOUT_CHECKOUT.to_vec();
    args.extend(["ls-remote", "--get-url", "origin"]);
    let origin = run_until(repo, &args, READ_TIMEOUT, stop)?;
    Ok(fetched
        .lines()
        .next()
        .is_some_and(|line| fetched_from(line, origin.trim_end_matches(['\r', '\n']))))
}

pub(super) fn fetched_from(line: &str, url: &str) -> bool {
    let source = line.rsplit('\t').next().unwrap_or_default();
    source
        .strip_suffix(url_in_fetch_head(url).as_str())
        .is_some_and(|name| name.is_empty() || name.ends_with("' of "))
}

fn url_in_fetch_head(url: &str) -> String {
    let (scheme, rest) = url
        .split_once("://")
        .map_or((String::new(), url), |(scheme, rest)| {
            (format!("{scheme}://"), rest)
        });
    let host_end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(host_end);
    let host = authority
        .split_once('@')
        .map_or(authority, |(_, host)| host);
    let full = format!("{scheme}{host}{path}");
    let trimmed = full.trim_end_matches('/');
    trimmed.strip_suffix(".git").unwrap_or(trimmed).to_owned()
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

fn git_dir(checkout: &Path) -> Option<PathBuf> {
    let dot_git = checkout.join(".git");
    let dir = if dot_git.is_dir() {
        dot_git
    } else {
        let pointer = path_io::read_to_string(&dot_git).ok()?;
        checkout.join(pointer.lines().next()?.strip_prefix("gitdir:")?.trim())
    };
    dir.join("HEAD").is_file().then_some(dir)
}

fn is_object_id(text: &str) -> bool {
    text.len() >= 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn head_ref(checkout: &Path) -> Option<HeadRef> {
    let text = path_io::read_to_string(&git_dir(checkout)?.join("HEAD")).ok()?;
    let content = text.trim_end();
    match content.strip_prefix("ref:") {
        Some(target) => target
            .trim()
            .strip_prefix("refs/heads/")
            .map(|name| HeadRef::Branch(name.to_owned())),
        None => is_object_id(content).then_some(HeadRef::Detached),
    }
}

#[derive(Debug)]
pub(super) struct Base {
    pub commit: String,
    pub name: String,
}

#[derive(Debug)]
struct Ref {
    commit: String,
    name: String,
    symref: String,
    upstream: String,
}

#[derive(Debug, Default)]
pub(super) struct Refs(Vec<Ref>);

impl Refs {
    pub(super) fn default_base(&self) -> Result<Base, WorktreeError> {
        self.row(&remote_ref("HEAD"))
            .filter(|head| !head.symref.is_empty())
            .map(|head| (&head.symref, &head.commit))
            .or_else(|| {
                ["main", "master"]
                    .into_iter()
                    .find_map(|branch| self.row(&remote_ref(branch)))
                    .map(|row| (&row.name, &row.commit))
            })
            .map(|(name, commit)| Base {
                commit: commit.clone(),
                name: name.strip_prefix(REMOTES).unwrap_or(name).to_owned(),
            })
            .ok_or_else(|| {
                WorktreeError::refused(
                    ErrorCode::NoDefaultBranch,
                    "cannot find the default branch: origin/HEAD, origin/main and origin/master are all missing; pass --create=<ref>",
                )
            })
    }

    pub(super) fn local(&self, branch: &str) -> Option<&str> {
        self.row(&local_ref(branch)).map(|row| row.commit.as_str())
    }

    pub(super) fn on_origin(&self, branch: &str) -> Option<&str> {
        self.row(&remote_ref(branch)).map(|row| row.commit.as_str())
    }

    pub(super) fn read(repo: &Path, branches: &[&str]) -> Result<Self, WorktreeError> {
        let mut args = vec![
            "for-each-ref".to_owned(),
            "--format=%(refname)%00%(objectname)%00%(symref)%00%(upstream)".to_owned(),
        ];
        args.extend(["HEAD", "main", "master"].map(remote_ref));
        for branch in branches {
            args.extend([local_ref(branch), remote_ref(branch)]);
        }
        let mut rows = Vec::new();
        for line in run(repo, &args)?.lines() {
            let mut fields = line.split('\0').map(str::to_owned);
            if let (Some(name), Some(commit), Some(symref), Some(upstream)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            {
                rows.push(Ref {
                    commit,
                    name,
                    symref,
                    upstream,
                });
            }
        }
        Ok(Self(rows))
    }

    fn row(&self, name: &str) -> Option<&Ref> {
        self.0.iter().find(|row| row.name == name)
    }

    pub(super) fn tracks_origin(&self, branch: &str) -> bool {
        self.row(&local_ref(branch))
            .is_some_and(|row| row.upstream == remote_ref(branch))
    }
}

fn local_ref(branch: &str) -> String {
    format!("refs/heads/{branch}")
}

fn remote_ref(branch: &str) -> String {
    format!("{REMOTES}origin/{branch}")
}

fn object_ids<const N: usize>(repo: &Path, names: [&str; N]) -> [Option<String>; N] {
    let mut found = [const { None }; N];
    if names.iter().any(|name| name.contains('\n')) {
        return found;
    }
    let listing = run_with_input(
        repo,
        &["cat-file", "--batch-check=%(objectname)"],
        names.join("\n").as_bytes(),
    )
    .unwrap_or_default();
    for (id, line) in found.iter_mut().zip(listing.lines()) {
        *id = is_object_id(line).then(|| line.to_owned());
    }
    found
}

pub(super) struct Requested {
    pub base: Option<Base>,
    pub branch_exists: bool,
    pub lock_digest: Option<String>,
}

pub(super) fn requested(repo: &Path, branch: &str, base: &str) -> Requested {
    let commit = format!("{base}^{{commit}}");
    let [local, id, lock_digest] = object_ids(
        repo,
        [&local_ref(branch), &commit, &format!("{commit}:{LOCKFILE}")],
    );
    Requested {
        base: id.map(|found| Base {
            commit: found,
            name: base.to_owned(),
        }),
        branch_exists: local.is_some(),
        lock_digest,
    }
}

pub(super) fn lock_digest(repo: &Path, commit: &str) -> Option<String> {
    let [id] = object_ids(repo, [&format!("{commit}:{LOCKFILE}")]);
    id
}

pub(super) fn is_branch_name(name: &str) -> bool {
    !name.starts_with('-')
        && name != "HEAD"
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(|ch: char| ch.is_ascii_control() || " *:?[\\^~".contains(ch))
        && name.split('/').all(|part| {
            !part.is_empty() && !part.starts_with('.') && part.strip_suffix(".lock").is_none()
        })
}

pub(super) fn admin_dir(checkout: &Path) -> Option<PathBuf> {
    git_dir(checkout).or_else(|| {
        line(checkout, &["rev-parse", "--absolute-git-dir"])
            .ok()
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
    })
}

pub(super) fn is_ancestor(repo: &Path, rev: &str, base: &str) -> bool {
    succeeds(repo, &["merge-base", "--is-ancestor", rev, base])
}
