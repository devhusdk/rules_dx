use core::time::Duration;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;
use dx_process_core::capture;
use dx_process_core::owned_dir::OwnedDir;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;

pub const RESOLVER_TIMEOUT: Duration = Duration::from_mins(30);

const DIRS: [(&str, &[&str]); 4] = [
    ("home", &["HOME", "USERPROFILE"]),
    ("cache", &["XDG_CACHE_HOME", "LOCALAPPDATA"]),
    ("config", &["XDG_CONFIG_HOME", "APPDATA"]),
    ("tmp", &["TMPDIR", "TEMP", "TMP"]),
];

const NETWORK: [&str; 11] = [
    "ALL_PROXY",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "JAVA_TOOL_OPTIONS",
    "NO_PROXY",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "all_proxy",
    "http_proxy",
    "https_proxy",
    "no_proxy",
];

#[derive(Debug)]
pub struct Scratch {
    root: OwnedDir,
    set: PathBuf,
}

impl Scratch {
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
        for variable in NETWORK {
            if let Some(value) = env::var_os(variable) {
                configured = configured.env(variable, value);
            }
        }
        if cfg!(windows)
            && let Some(root) = env::var_os("SystemRoot")
        {
            let _kept = configured.env("SystemRoot", root);
        }
        command
    }

    #[must_use]
    #[inline]
    pub fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }
    #[inline]
    pub fn new() -> Result<Self, Error> {
        let failed = |error: io::Error| Error::new(format!("scratch directory: {error}"));
        let root = OwnedDir::create(&env::temp_dir(), "dx-lock").map_err(failed)?;
        let set = root.path().join("set");
        fs::create_dir_all(&set).map_err(failed)?;
        for (dir, _) in DIRS {
            fs::create_dir_all(root.path().join(dir)).map_err(failed)?;
        }
        Ok(Self { root, set })
    }

    #[inline]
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

    #[must_use]
    #[inline]
    pub fn set(&self) -> &Path {
        &self.set
    }

    #[must_use]
    #[inline]
    pub fn tmp(&self) -> PathBuf {
        self.root.path().join("tmp")
    }
}
