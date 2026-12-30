use core::time::Duration;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;
use dx_http::github::encode_path;
use dx_process_core::owned_dir::OwnedDir;
use dx_process_core::{NETWORK_ENV, capture};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;

pub const RESOLVER_TIMEOUT: Duration = Duration::from_mins(30);

const DIRS: [(&str, &[&str]); 7] = [
    ("home", &["HOME", "USERPROFILE"]),
    ("home/AppData/Local", &["LOCALAPPDATA"]),
    ("home/AppData/Roaming", &["APPDATA"]),
    ("cache", &["XDG_CACHE_HOME"]),
    ("config", &["XDG_CONFIG_HOME"]),
    (
        "programs",
        &["ProgramData", "ProgramFiles", "ProgramFiles(x86)"],
    ),
    ("tmp", &["TMPDIR", "TEMP", "TMP"]),
];

const RESOLVER_NETWORK: [&str; 3] = ["ALL_PROXY", "JAVA_TOOL_OPTIONS", "all_proxy"];

const RUNFILES: [&str; 2] = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE"];

const MACHINE_DIRS: [&str; 3] = ["ProgramData", "ProgramFiles", "ProgramFiles(x86)"];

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
        let mut configured = command
            .env_clear()
            .env("PATH", self.root.path().join("bin"))
            .current_dir(&self.set);
        for (dir, variables) in DIRS {
            for variable in variables {
                configured = configured.env(variable, self.root.path().join(dir));
            }
        }
        for variable in NETWORK_ENV
            .into_iter()
            .chain(RESOLVER_NETWORK)
            .chain(RUNFILES)
        {
            if let Some(value) = env::var_os(variable) {
                configured = configured.env(variable, value);
            }
        }
        if cfg!(windows)
            && let Some(root) = env::var_os("SystemRoot")
        {
            let shell = Path::new(&root).join("System32").join("cmd.exe");
            let _kept = configured.env("SystemRoot", root).env("ComSpec", shell);
        }
        command
    }

    #[must_use]
    #[inline]
    pub fn msvc_command<P>(&self, program: P) -> Command
    where
        P: AsRef<OsStr>,
    {
        let mut command = self.command(program);
        if cfg!(windows) {
            for variable in MACHINE_DIRS {
                let _kept = match env::var_os(variable) {
                    Some(value) => command.env(variable, value),
                    None => command.env_remove(variable),
                };
            }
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
        let temp = env::temp_dir().canonicalize().map_err(failed)?;
        let root =
            OwnedDir::create(&dx_path::without_verbatim(&temp), "dx-lock").map_err(failed)?;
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
    pub fn set_url(&self) -> String {
        let path = dx_path::posix(&dx_path::without_verbatim(&self.set));
        let path = path.trim_start_matches('/');
        match path.split_once(":/") {
            Some((drive, rest)) if drive.len() == 1 => {
                format!("file:/{drive}:/{}/", encode_path(rest))
            }
            _ => format!("file:/{}/", encode_path(path)),
        }
    }

    #[must_use]
    #[inline]
    pub fn tmp(&self) -> PathBuf {
        self.root.path().join("tmp")
    }
}
