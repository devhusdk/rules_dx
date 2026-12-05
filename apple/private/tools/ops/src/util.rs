use std::env;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
/// The failure.
pub struct Failure {
    /// The code.
    pub code: u8,
    /// The message.
    pub message: String,
}

/// The outcome.
pub type Outcome = Result<u8, Failure>;

/// The env.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Implements usage.
#[inline]
pub fn usage(message: impl Into<String>) -> Failure {
    Failure {
        code: 2,
        message: message.into(),
    }
}

/// Implements reject.
#[inline]
pub fn reject(message: impl Into<String>) -> Failure {
    Failure {
        code: 1,
        message: message.into(),
    }
}

/// Implements missing.
#[inline]
pub fn missing(message: impl Into<String>) -> Failure {
    Failure {
        code: 127,
        message: message.into(),
    }
}

#[must_use]
/// Implements process env.
#[inline]
pub fn process_env(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

#[must_use]
/// Implements exit code.
#[inline]
pub fn exit_code(code: Option<i32>) -> u8 {
    code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// The cmd.
pub struct Cmd {
    /// The args.
    pub args: Vec<String>,
    /// The env.
    pub env: Vec<(String, String)>,
    /// The program.
    pub program: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The output.
pub struct Output {
    /// The code.
    pub code: Option<i32>,
    /// The stderr.
    pub stderr: String,
    /// The stdout.
    pub stdout: String,
}

impl Output {
    #[must_use]
    /// Implements success.
    #[inline]
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// The runner.
pub trait Runner {
    /// Implements capture.
    fn capture(&self, cmd: &Cmd) -> Output;
    /// Implements inherit.
    fn inherit(&self, cmd: &Cmd) -> Option<i32>;
}

/// The system.
pub struct System;

fn command(cmd: &Cmd) -> Command {
    let mut command = Command::new(&cmd.program);
    let _unused1 = command.args(&cmd.args).envs(cmd.env.iter().cloned());
    let _unused2 = command.stdin(Stdio::null());
    command
}

impl Runner for System {
    #[inline]
    fn capture(&self, cmd: &Cmd) -> Output {
        match command(cmd).output() {
            Ok(output) => Output {
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            },
            Err(error) => Output {
                code: None,
                stderr: error.to_string(),
                stdout: String::new(),
            },
        }
    }

    #[inline]
    fn inherit(&self, cmd: &Cmd) -> Option<i32> {
        let status = command(cmd).status().ok()?;
        status.code()
    }
}

/// # Errors
/// Returns a usage failure when `TMPDIR` is unset or the directory cannot be made.
#[inline]
pub fn scratch(env: Env<'_>, name: &str) -> Result<tempfile::TempDir, Failure> {
    let root = env("TMPDIR").ok_or_else(|| usage("TMPDIR names the scratch directory"))?;
    tempfile::Builder::new()
        .prefix(&format!("dx-{name}."))
        .tempdir_in(&root)
        .map_err(|error| {
            usage(format!(
                "cannot create a scratch directory in {root}: {error}"
            ))
        })
}

/// The bundle limits.
pub const BUNDLE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 0x0004_0000,
    max_entry_bytes: 4 << 30,
    max_total_bytes: 16 << 30,
};

/// # Errors
/// Returns the error of a member that is unsafe, over [`BUNDLE_LIMITS`] or unreadable.
#[inline]
pub fn unzip(archive: &Path, dest: &Path) -> io::Result<()> {
    dx_archive::extract(archive, dx_archive::Format::Zip, dest, BUNDLE_LIMITS).map(drop)
}

#[must_use]
/// Implements has extension.
#[inline]
pub fn has_extension(name: &str, ext: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(ext))
}
