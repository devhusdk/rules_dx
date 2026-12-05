use alloc::fmt;
use core::error::Error;
use core::iter::once;
use core::time::Duration;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use crate::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, Exit, run_command_with_input,
};

/// The timeout for commands that do not set one.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

const GIT_ENV: [&str; 5] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
];

const DURATION_UNITS: [(u128, usize, &str); 4] = [
    (1_000_000_000, 9, "s"),
    (1_000_000, 6, "ms"),
    (1_000, 3, "\u{b5}s"),
    (1, 0, "ns"),
];

static GIT_PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// How to run a captured command.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RunOptions {
    /// Leave the child in the foreground process group.
    pub foreground: bool,
    /// Fail when the child writes more than this many bytes.
    pub max_bytes: Option<usize>,
}

impl RunOptions {
    /// Leaves the child in the foreground process group.
    #[inline]
    #[must_use]
    pub const fn with_foreground(mut self) -> Self {
        self.foreground = true;
        self
    }

    /// Fails when the child writes more than `max_bytes`.
    #[inline]
    #[must_use]
    pub const fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = Some(max_bytes);
        self
    }
}

/// The finished result of a captured command.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Captured {
    /// The exit code, or `None` when a signal ended the child.
    pub code: Option<i32>,
    /// The program and its arguments.
    pub command: String,
    /// What the child wrote to stderr.
    pub stderr: Vec<u8>,
    /// What the child wrote to stdout.
    pub stdout: Vec<u8>,
}

impl Captured {
    /// Returns `self` when the command exited with code 0.
    ///
    /// # Errors
    ///
    /// Returns [`RunError::Failed`] for any other exit.
    #[inline]
    pub fn into_success(self) -> Result<Self, RunError> {
        if self.success() {
            return Ok(self);
        }
        Err(RunError::Failed {
            stderr: self.stderr_text(),
            command: self.command,
            code: self.code,
        })
    }

    /// Builds a finished result.
    #[must_use]
    #[inline]
    pub const fn new(code: Option<i32>, command: String, stderr: Vec<u8>, stdout: Vec<u8>) -> Self {
        Self {
            code,
            command,
            stderr,
            stdout,
        }
    }

    /// The trimmed stderr as text.
    #[inline]
    #[must_use]
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).trim().to_owned()
    }

    /// The stdout as text.
    #[inline]
    #[must_use]
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// True when the command exited with code 0.
    #[inline]
    #[must_use]
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// Why a captured command did not succeed.
#[derive(Debug)]
#[non_exhaustive]
pub enum RunError {
    /// The command ran and failed.
    Failed {
        /// The code, or `None` for a signal.
        code: Option<i32>,
        /// The program and its arguments.
        command: String,
        /// The trimmed stderr.
        stderr: String,
    },
    /// The command wrote more than the limit.
    OutputTooLarge {
        /// The program and its arguments.
        command: String,
        /// The byte limit.
        limit: usize,
    },
    /// The command could not start.
    Spawn {
        /// The program and its arguments.
        command: String,
        /// The spawn error.
        source: io::Error,
    },
    /// The command ran past its timeout.
    TimedOut {
        /// The program and its arguments.
        command: String,
        /// The timeout.
        timeout: Duration,
    },
}

impl RunError {
    /// The stderr of a failed command, or an empty string.
    #[inline]
    #[must_use]
    pub fn stderr(&self) -> &str {
        if let Self::Failed {
            ref stderr,
            code: ref _code,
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
                ref timeout,
            } => {
                write!(
                    f,
                    "{command} timed out after {}",
                    format_duration(timeout)
                )
            }
            Self::OutputTooLarge {
                ref command,
                ref limit,
            } => {
                write!(f, "{command} wrote more than {limit} bytes")
            }
            Self::Failed {
                ref command,
                ref code,
                ref stderr,
            } => {
                let status = code.map_or_else(
                    || "a signal".to_owned(),
                    |exit_code| format!("exit {exit_code}"),
                );
                if stderr.is_empty() {
                    write!(f, "{command} failed with {status}")
                } else {
                    write!(f, "{command} failed: {stderr}")
                }
            }
        }
    }
}

impl Error for RunError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &str {
        match *self {
            Self::Failed {
                code: ref _code,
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

/// Formats a duration for messages, such as `1s`, `300ms` or `1.5s`.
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

/// Runs `git` in `cwd`.
#[inline]
#[must_use]
pub fn git(cwd: &Path) -> Command {
    git_with(git_program(), cwd)
}

/// Runs `git` in `cwd` without the repository variables of the caller.
#[inline]
#[must_use]
pub fn git_isolated(cwd: &Path) -> Command {
    let mut command = git(cwd);
    for name in GIT_ENV {
        let _: &mut Command = command.env_remove(name);
    }
    command
}

/// The program that runs `git`.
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

/// Sets the program that runs `git`; the first call wins.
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

/// Runs `command` and captures its output.
///
/// # Errors
///
/// Returns [`RunError`] when the command cannot start, times out, or writes too much.
#[inline]
pub fn run_captured(command: &mut Command, timeout: Duration) -> Result<Captured, RunError> {
    run_captured_with_input(command, None, timeout)
}

/// Runs `command` with `input` on stdin and captures its output.
///
/// # Errors
///
/// Returns [`RunError`] when the command cannot start, times out, or writes too much.
#[inline]
pub fn run_captured_with_input(
    command: &mut Command,
    input: Option<&[u8]>,
    timeout: Duration,
) -> Result<Captured, RunError> {
    run_captured_with(command, input, timeout, RunOptions::default())
}

/// Runs `command` with `input` and `options` and captures its output.
///
/// # Errors
///
/// Returns [`RunError`] when the command cannot start, times out, or writes too much.
#[inline]
pub fn run_captured_with(
    command: &mut Command,
    input: Option<&[u8]>,
    timeout: Duration,
    options: RunOptions,
) -> Result<Captured, RunError> {
    let label = describe(command);
    let capture = CapturePolicy {
        max_bytes: options.max_bytes.unwrap_or(usize::MAX),
    };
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
        source,
    })?;
    match outcome {
        ChildOutcome::Finished {
            exit,
            stdout,
            stderr,
        } => Ok(Captured {
            command: label,
            code: match exit {
                Exit::Code(code) => Some(code),
                Exit::Signal(_) => None,
            },
            stdout,
            stderr,
        }),
        ChildOutcome::TimedOut => Err(RunError::TimedOut {
            command: label,
            timeout,
        }),
        ChildOutcome::OutputTooLarge { limit } => Err(RunError::OutputTooLarge {
            command: label,
            limit,
        }),
    }
}

/// Runs `command` and fails unless it exits with code 0.
///
/// # Errors
///
/// Returns [`RunError`] when the command cannot start, times out, writes too much, or fails.
#[inline]
pub fn run_checked(command: &mut Command, timeout: Duration) -> Result<Captured, RunError> {
    run_captured(command, timeout)?.into_success()
}

/// Runs `command` with `options` and fails unless it exits with code 0.
///
/// # Errors
///
/// Returns [`RunError`] when the command cannot start, times out, writes too much, or fails.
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
