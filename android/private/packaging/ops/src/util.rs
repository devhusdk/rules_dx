use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture::run_captured;

const TOOL_TIMEOUT: Duration = Duration::from_mins(30);

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Failure {
    pub code: u8,
    pub message: String,
}

pub type Outcome = Result<u8, Failure>;

#[derive(Debug)]
pub struct Captured {
    pub code: Option<i32>,
    pub text: String,
}

impl Captured {
    pub(crate) fn first_reason(&self) -> &str {
        self.text
            .lines()
            .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with("at "))
            .unwrap_or_default()
    }

    pub(crate) fn line_starts(&self, prefix: &str) -> bool {
        self.text.lines().any(|line| line.starts_with(prefix))
    }

    pub(crate) fn success(&self) -> bool {
        self.code == Some(0)
    }
}

pub(crate) fn usage<S>(message: S) -> Failure
where
    S: Into<String>,
{
    Failure {
        code: 2,
        message: message.into(),
    }
}

pub(crate) fn reject<S>(message: S) -> Failure
where
    S: Into<String>,
{
    Failure {
        code: 1,
        message: message.into(),
    }
}

pub(crate) fn missing<S>(message: S) -> Failure
where
    S: Into<String>,
{
    Failure {
        code: 127,
        message: message.into(),
    }
}

pub(crate) fn scratch_beside(base: &Path) -> io::Result<tempfile::TempDir> {
    let mut prefix = base.file_name().unwrap_or_default().to_os_string();
    prefix.push(".dx-work.");
    tempfile::Builder::new()
        .prefix(&prefix)
        .tempdir_in(base.parent().unwrap_or_else(|| Path::new("")))
}

pub(crate) fn runnable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

pub(crate) fn caller_path(value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let base = env::var_os("BUILD_WORKING_DIRECTORY")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_default();
    base.join(path)
}

pub(crate) fn capture(command: &mut Command) -> Captured {
    match run_captured(command, TOOL_TIMEOUT) {
        Ok(output) => {
            let mut text = output.stdout_text();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            Captured {
                code: output.code,
                text,
            }
        }
        Err(error) => Captured {
            code: None,
            text: error.to_string(),
        },
    }
}

pub(crate) fn passes(command: &mut Command) -> bool {
    match run_captured(command, TOOL_TIMEOUT) {
        Ok(output) => {
            let _shown: io::Result<()> = io::stdout().write_all(&output.stdout);
            let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
            output.success()
        }
        Err(error) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "{error}");
            false
        }
    }
}

pub(crate) fn apks_in(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|end| end == "apk") && path.is_file())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}
