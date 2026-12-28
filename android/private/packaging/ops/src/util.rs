use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture::run_captured;

const TOOL_TIMEOUT: Duration = Duration::from_mins(30);

#[derive(Debug)]
pub struct Captured {
    pub code: Option<i32>,
    pub text: String,
}

impl Captured {
    pub(crate) fn first_reason(&self) -> &str {
        self.text
            .lines()
            .find(|line| {
                let line = line.trim_start();
                !line.is_empty() && !line.starts_with("at ") && !line.starts_with("Picked up ")
            })
            .unwrap_or_default()
    }

    pub(crate) fn line_starts(&self, prefix: &str) -> bool {
        self.text.lines().any(|line| line.starts_with(prefix))
    }

    pub(crate) fn success(&self) -> bool {
        self.code == Some(0)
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
    dx_host_env::caller_dir(|name| env::var_os(name)).join(value)
}

pub(crate) fn capture(command: &mut Command) -> Captured {
    match run_captured(command, TOOL_TIMEOUT) {
        Ok(output) => Captured {
            code: output.code,
            text: output.combined_text(),
        },
        Err(error) => Captured {
            code: None,
            text: error.to_string(),
        },
    }
}

pub(crate) fn printed(command: &mut Command) -> Option<String> {
    run_captured(command, TOOL_TIMEOUT)
        .ok()
        .filter(dx_process_core::capture::Captured::success)
        .map(|output| output.stdout_text().trim().to_owned())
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
