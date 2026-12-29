use alloc::fmt;
use core::error::Error;
use core::iter::once;
use core::time::Duration;
use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use crate::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, Exit, run_command_with_input,
};
use crate::state_loss;
use dx_path::without_verbatim;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

pub const TAIL_LINES: usize = 20;

pub const TAIL_BYTES: usize = 4000;

const GIT_ENV: [&str; 5] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
];

const GIT_CEILINGS: &str = "GIT_CEILING_DIRECTORIES";

const DURATION_UNITS: [(u128, usize, &str); 4] = [
    (1_000_000_000, 9, "s"),
    (1_000_000, 6, "ms"),
    (1_000, 3, "\u{b5}s"),
    (1, 0, "ns"),
];

static GIT_PROGRAM: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RunOptions {
    pub foreground: bool,
}

impl RunOptions {
    #[inline]
    #[must_use]
    pub const fn with_foreground(mut self) -> Self {
        self.foreground = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Captured {
    pub code: Option<i32>,
    pub command: String,
    pub signal: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

impl Captured {
    #[inline]
    pub fn into_success(self) -> Result<Self, RunError> {
        if self.success() {
            return Ok(self);
        }
        Err(RunError::Failed {
            exit: self.exit(),
            stderr: self.stderr_text(),
            command: self.command,
        })
    }

    #[inline]
    #[must_use]
    pub fn exit(&self) -> Exit {
        Exit::new(self.code, self.signal)
    }

    #[inline]
    #[must_use]
    pub fn failure(&self) -> String {
        let status = format!("{} {}", self.command, self.exit());
        let tail = output_tail(&format!("{}\n{}", self.stdout_text(), self.stderr_text()));
        if tail.is_empty() {
            status
        } else {
            format!("{status}\n{tail}")
        }
    }

    #[inline]
    pub fn into_git_stdout(self) -> Result<Vec<u8>, GitError> {
        if self.success() {
            return Ok(self.stdout);
        }
        Err(GitError::Exit {
            exit: self.exit(),
            stderr: self.stderr,
            stdout: self.stdout,
        })
    }

    #[must_use]
    #[inline]
    pub const fn new(code: Option<i32>, command: String, stderr: Vec<u8>, stdout: Vec<u8>) -> Self {
        Self {
            code,
            command,
            signal: None,
            stderr,
            stdout,
        }
    }

    #[inline]
    #[must_use]
    pub fn shell_code(&self) -> i32 {
        match (self.code, self.signal) {
            (Some(code), _) => code,
            (None, Some(signal)) => Exit::Signal(signal).shell_code(),
            (None, None) => 1,
        }
    }

    #[inline]
    #[must_use]
    pub fn combined_text(&self) -> String {
        let mut text = self.stdout_text();
        text.push_str(&String::from_utf8_lossy(&self.stderr));
        text
    }

    #[inline]
    #[must_use]
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).trim().to_owned()
    }

    #[inline]
    #[must_use]
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    #[inline]
    #[must_use]
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum RunError {
    Failed {
        exit: Exit,
        command: String,
        stderr: String,
    },
    OutputTooLarge {
        command: String,
        limit: usize,
    },
    Spawn {
        command: String,
        source: io::Error,
    },
    TimedOut {
        command: String,
        output: String,
        timeout: Duration,
    },
}

impl RunError {
    #[inline]
    #[must_use]
    pub fn stderr(&self) -> &str {
        if let Self::Failed {
            ref stderr,
            exit: ref _exit,
            command: ref _command,
        } = *self
        {
            stderr
        } else {
            ""
        }
    }
}

impl fmt::Display for RunError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Spawn {
                ref command,
                ref source,
            } => write!(f, "cannot run {command}: {source}"),
            Self::TimedOut {
                ref command,
                ref output,
                ref timeout,
            } => {
                write!(f, "{command} timed out after {}", format_duration(timeout))?;
                if output.is_empty() {
                    Ok(())
                } else {
                    write!(f, "\n{output}")
                }
            }
            Self::OutputTooLarge {
                ref command,
                ref limit,
            } => {
                write!(f, "{command} wrote more than {limit} bytes")
            }
            Self::Failed {
                ref command,
                ref exit,
                ref stderr,
            } => {
                if stderr.is_empty() {
                    write!(f, "{command} {exit}")
                } else {
                    write!(f, "{command} {exit}: {stderr}")
                }
            }
        }
    }
}

impl Error for RunError {
    #[inline]
    fn description(&self) -> &str {
        match *self {
            Self::Failed {
                exit: ref _exit,
                command: ref _command,
                stderr: ref _stderr,
            } => "command failed",
            Self::OutputTooLarge {
                command: ref _command,
                limit: ref _limit,
            } => "command wrote too much",
            Self::Spawn {
                command: ref _command,
                source: ref _source,
            } => "command could not start",
            Self::TimedOut {
                command: ref _command,
                output: ref _output,
                timeout: ref _timeout,
            } => "command timed out",
        }
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        if let Self::Spawn {
            ref source,
            command: ref _command,
        } = *self
        {
            Some(source)
        } else {
            None
        }
    }
}

#[must_use]
#[inline]
pub fn output_tail(output: &str) -> String {
    let lines: Vec<&str> = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let joined = lines
        .get(lines.len().saturating_sub(TAIL_LINES)..)
        .unwrap_or_default()
        .join("\n");
    let excess = joined.len().saturating_sub(TAIL_BYTES);
    if excess == 0 {
        return joined;
    }
    let start = joined.ceil_char_boundary(excess);
    format!("...{}", joined.get(start..).unwrap_or_default())
}

#[must_use]
#[inline]
pub fn format_duration(duration: &Duration) -> String {
    let nanos = duration.as_nanos();
    let (scale, digits, unit) = DURATION_UNITS
        .iter()
        .find(|&&(scale, _, _)| nanos >= scale)
        .or(DURATION_UNITS.last())
        .copied()
        .unwrap_or((1, 0, "ns"));
    let whole = nanos.checked_div(scale).unwrap_or(0);
    let remainder = nanos.checked_rem(scale).unwrap_or(0);
    let padded = format!("{remainder:0digits$}");
    let fraction = padded.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{whole}{unit}")
    } else {
        format!("{whole}.{fraction}{unit}")
    }
}

pub const DEFAULT_BRANCH_CANDIDATES: [&str; 4] = ["origin/main", "main", "origin/master", "master"];

#[inline]
#[must_use]
pub fn git(cwd: &Path) -> Command {
    git_with(git_program(), cwd)
}

#[inline]
#[must_use]
pub fn git_ignores(root: &Path, path: &Path) -> bool {
    if no_repository(root) {
        return false;
    }
    check_ignore(&mut git(root), path)
}

#[inline]
#[must_use]
pub fn git_ignores_in_workspace(workspace: &Path, path: &Path) -> bool {
    let mut command = git(workspace);
    if git_ignores(workspace, Path::new(".bazelrc")) {
        let _: &mut Command = command.arg("--work-tree=.");
    }
    check_ignore(&mut command, path)
}

#[inline]
#[must_use]
pub fn outside_repository(root: &Path) -> bool {
    finds_no_repository(&git_isolated(root))
}

#[inline]
#[must_use]
pub fn no_repository(root: &Path) -> bool {
    finds_no_repository(&git(root))
}

#[inline]
#[must_use]
pub fn finds_no_repository(git: &Command) -> bool {
    let Some(root) = git.get_current_dir() else {
        return false;
    };
    variable_of(git, "GIT_DIR").is_none()
        && matches!(repository_above(root, &ceilings_of(git)), Ok(None))
}

fn variable_of(command: &Command, name: &str) -> Option<OsString> {
    command
        .get_envs()
        .find(|&(key, _)| key == name)
        .map_or_else(
            || env::var_os(name),
            |(_, value)| value.map(OsStr::to_os_string),
        )
}

fn ceilings_of(git: &Command) -> Vec<PathBuf> {
    let given = variable_of(git, GIT_CEILINGS).unwrap_or_default();
    env::split_paths(&given)
        .filter(|ceiling| ceiling.is_absolute())
        .map(|ceiling| ceiling.canonicalize().unwrap_or(ceiling))
        .collect()
}

fn repository_above(root: &Path, ceilings: &[PathBuf]) -> io::Result<Option<PathBuf>> {
    let start = root.canonicalize()?;
    let searched = start
        .ancestors()
        .take_while(|above| *above == start || !ceilings.iter().any(|ceiling| ceiling == above));
    for above in searched {
        match above.join(".git").symlink_metadata() {
            Ok(_) => return Ok(Some(above.to_path_buf())),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

#[inline]
#[must_use]
pub fn git_ignores_none(root: &Path, paths: &[&Path]) -> bool {
    let mut command = git(root);
    if env::var_os("GIT_DIR").is_none() {
        match repository_above(root, &ceilings_of(&command)) {
            Ok(None) => return true,
            Ok(Some(repository)) if stop_above(&mut command, &repository).is_ok() => {}
            Ok(Some(_)) | Err(_) => return false,
        }
    }
    let _: &mut Command = command.args(["check-ignore", "--"]).args(paths);
    run_captured(&mut command, DEFAULT_TIMEOUT).is_ok_and(|output| output.code == Some(1i32))
}

// Why: Git passes over a repository it cannot read and answers from the next one above it.
fn stop_above(command: &mut Command, repository: &Path) -> Result<(), env::JoinPathsError> {
    let own = repository.parent().map(without_verbatim);
    let given = env::var_os(GIT_CEILINGS).unwrap_or_default();
    let ceilings = env::join_paths(own.into_iter().chain(env::split_paths(&given)))?;
    let _: &mut Command = command.env(GIT_CEILINGS, ceilings);
    Ok(())
}

fn check_ignore(command: &mut Command, path: &Path) -> bool {
    let _: &mut Command = command.args(["check-ignore", "--quiet", "--"]).arg(path);
    run_captured(command, DEFAULT_TIMEOUT).is_ok_and(|output| output.success())
}

#[inline]
#[must_use]
pub fn git_isolated(cwd: &Path) -> Command {
    let mut command = git(cwd);
    for name in GIT_ENV {
        let _: &mut Command = command.env_remove(name);
    }
    command
}

#[inline]
#[must_use]
pub fn git_program() -> &'static Path {
    GIT_PROGRAM
        .get()
        .map_or_else(|| Path::new("git"), PathBuf::as_path)
}

fn git_with(program: &Path, cwd: &Path) -> Command {
    let mut command = Command::new(program);
    let _: &mut Command = command.current_dir(cwd);
    command
}

#[inline]
pub fn init_git_program(program: PathBuf) {
    drop(GIT_PROGRAM.set(program));
}

fn describe(command: &Command) -> String {
    let program = Path::new(command.get_program())
        .file_name()
        .map_or_else(|| command.get_program(), OsStr::new);
    once(program)
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

// Why: a missing working directory fails the spawn with the same error as a missing program.
fn blame_missing_dir(command: &Command, source: io::Error) -> io::Error {
    match command.get_current_dir() {
        Some(dir)
            if matches!(
                source.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) && !dir.exists() =>
        {
            io::Error::new(
                source.kind(),
                format!("working directory {} does not exist", dir.display()),
            )
        }
        _ => source,
    }
}

#[inline]
pub fn run_captured(command: &mut Command, timeout: Duration) -> Result<Captured, RunError> {
    run_captured_with_input(command, None, timeout)
}

#[inline]
pub fn run_captured_with_input(
    command: &mut Command,
    input: Option<&[u8]>,
    timeout: Duration,
) -> Result<Captured, RunError> {
    run_captured_with(command, input, timeout, RunOptions::default())
}

#[inline]
pub fn run_captured_with(
    command: &mut Command,
    input: Option<&[u8]>,
    timeout: Duration,
    options: RunOptions,
) -> Result<Captured, RunError> {
    let label = describe(command);
    let capture = CapturePolicy::new(usize::MAX);
    let outcome = run_command_with_input(
        command,
        input,
        &capture,
        timeout,
        if options.foreground {
            Descendants::Foreground
        } else {
            Descendants::Owned
        },
        CleanupBudget::STANDARD,
        &|| None,
    )
    .map_err(|source| RunError::Spawn {
        command: label.clone(),
        source: blame_missing_dir(command, source),
    })?;
    match outcome {
        ChildOutcome::Finished {
            exit,
            stdout,
            stderr,
        } => {
            state_loss::observe(
                once(command.get_program()).chain(command.get_args()),
                &stderr,
            );
            Ok(Captured {
                command: label,
                code: match exit {
                    Exit::Code(code) => Some(code),
                    Exit::Signal(_) => None,
                },
                signal: match exit {
                    Exit::Code(_) => None,
                    Exit::Signal(signal) => Some(signal),
                },
                stdout,
                stderr,
            })
        }
        ChildOutcome::TimedOut { stderr, stdout } => Err(RunError::TimedOut {
            command: label,
            output: output_tail(&format!(
                "{}\n{}",
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            )),
            timeout,
        }),
        ChildOutcome::OutputTooLarge { limit } => Err(RunError::OutputTooLarge {
            command: label,
            limit,
        }),
    }
}

#[derive(Debug)]
#[non_exhaustive]
pub enum GitError {
    Exit {
        exit: Exit,
        stderr: Vec<u8>,
        stdout: Vec<u8>,
    },
    Run(RunError),
}

impl GitError {
    #[inline]
    #[must_use]
    pub fn stderr_text(&self) -> String {
        match *self {
            Self::Exit { ref stderr, .. } => String::from_utf8_lossy(stderr).trim().to_owned(),
            Self::Run(ref error) => error.to_string(),
        }
    }
}

impl fmt::Display for GitError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Exit { exit, .. } => {
                write!(f, "git {exit}: {}", self.stderr_text())
            }
            Self::Run(ref error) => error.fmt(f),
        }
    }
}

impl Error for GitError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Exit { .. } => None,
            Self::Run(ref error) => Some(error),
        }
    }
}

impl From<RunError> for GitError {
    #[inline]
    fn from(error: RunError) -> Self {
        Self::Run(error)
    }
}

#[inline]
pub fn run_git_command(command: &mut Command, timeout: Duration) -> Result<Vec<u8>, GitError> {
    run_captured(command, timeout)?.into_git_stdout()
}

#[inline]
pub fn run_git<S>(workspace: &Path, args: &[S]) -> Result<Vec<u8>, GitError>
where
    S: AsRef<OsStr>,
{
    let mut command = git(workspace);
    let _configured = command.args(args);
    run_git_command(&mut command, DEFAULT_TIMEOUT)
}

#[inline]
pub fn run_checked(command: &mut Command, timeout: Duration) -> Result<Captured, RunError> {
    run_captured(command, timeout)?.into_success()
}

#[inline]
pub fn run_checked_with(
    command: &mut Command,
    timeout: Duration,
    options: RunOptions,
) -> Result<Captured, RunError> {
    run_captured_with(command, None, timeout, options)?.into_success()
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod capture_tests;
