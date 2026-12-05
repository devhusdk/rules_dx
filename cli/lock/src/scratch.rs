use core::time::Duration;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;
use dx_process_core::capture;
use std::ffi::OsStr;
use std::fs;
use std::io;

/// Resolver timeout.
pub const RESOLVER_TIMEOUT: Duration = Duration::from_mins(30);

const DIRS: [(&str, &[&str]); 4] = [
    ("home", &["HOME", "USERPROFILE"]),
    ("cache", &["XDG_CACHE_HOME", "LOCALAPPDATA"]),
    ("config", &["XDG_CONFIG_HOME", "APPDATA"]),
    ("tmp", &["TMPDIR", "TEMP", "TMP"]),
];

/// Scratch.
#[derive(Debug)]
pub struct Scratch {
    root: tempfile::TempDir,
    set: PathBuf,
}

impl Scratch {
    /// Command.
    #[must_use]
    #[inline]
    pub fn command<P>(&self, program: P) -> Command
    where
        P: AsRef<OsStr>,
    {
        let mut command = Command::new(program);
        let mut configured = command.env_clear().env("PATH", "").current_dir(&self.set);
        for (dir, variables) in DIRS {
            for variable in variables {
                configured = configured.env(variable, self.root.path().join(dir));
            }
        }
        command
    }

    /// Home.
    #[must_use]
    #[inline]
    pub fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }
    /// New.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn new() -> Result<Self, Error> {
        let failed = |error: io::Error| Error::new(format!("scratch directory: {error}"));
        let root = tempfile::Builder::new()
            .prefix("dx-lock-")
            .tempdir()
            .map_err(failed)?;
        let set = root.path().join("set");
        fs::create_dir_all(&set).map_err(failed)?;
        for (dir, _) in DIRS {
            fs::create_dir_all(root.path().join(dir)).map_err(failed)?;
        }
        Ok(Self { root, set })
    }

    /// Run.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn run(command: &mut Command, timeout: Duration) -> Result<Vec<u8>, Error> {
        let captured = capture::run_captured(command, timeout)
            .map_err(|error| Error::new(error.to_string()))?;
        if captured.success() {
            return Ok(captured.stdout);
        }
        let status = captured
            .code
            .map_or_else(|| "a signal".to_owned(), |code| format!("exit {code}"));
        Err(Error::new(format!(
            "{} failed with {status}:\n{}{}",
            captured.command,
            captured.stdout_text(),
            captured.stderr_text()
        )))
    }

    /// Set.
    #[must_use]
    #[inline]
    pub fn set(&self) -> &Path {
        &self.set
    }

    /// Tmp.
    #[must_use]
    #[inline]
    pub fn tmp(&self) -> PathBuf {
        self.root.path().join("tmp")
    }
}
