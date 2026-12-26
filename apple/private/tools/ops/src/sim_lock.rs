use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use dx_error::tool::{Failure, reject, usage};
use dx_os_sys_core::fs::inode;

use crate::util::Env;
use crate::xcode::{GETCONF, Tools};

fn broken(path: &Path, error: &io::Error) -> Failure {
    reject(format!(
        "cannot use the simulator lock {}: {error}",
        path.display()
    ))
}

#[inline]
pub fn path(tools: &Tools<'_>, udid: &str) -> Result<PathBuf, Failure> {
    // Why: macOS derives this directory from the user alone, so tests with another HOME or TMPDIR meet at one file.
    let cache = tools.tool(GETCONF, &["DARWIN_USER_CACHE_DIR"]);
    let dir = cache.stdout.trim();
    if !cache.success() || dir.is_empty() {
        return Err(reject(format!(
            "{GETCONF} DARWIN_USER_CACHE_DIR names no directory for the simulator lock: {}",
            cache.stderr
        )));
    }
    Ok(Path::new(dir).join(format!("dx-ios-simulator-{udid}.lock")))
}

#[must_use]
#[inline]
pub fn holder(env: Env<'_>, pid: &str) -> String {
    let test = env("TEST_TARGET").unwrap_or_else(|| "a test without TEST_TARGET".to_owned());
    let place = env("TEST_SRCDIR").unwrap_or_else(|| "an unknown directory".to_owned());
    format!("{test} (pid {pid}, in {place})")
}

#[inline]
pub fn take(mut file: &File, path: &Path, udid: &str, holder: &str) -> Result<(), Failure> {
    let failed = |error: io::Error| broken(path, &error);
    let opened = file.metadata().map_err(failed)?;
    let named = fs::metadata(path).map_err(failed)?;
    if inode(&opened) != inode(&named) {
        return Err(usage(format!(
            "the test runner opened another file than the simulator lock {}",
            path.display()
        )));
    }
    match file.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            let by = fs::read_to_string(path).map_err(failed)?;
            return Err(reject(format!(
                "simulator {udid} is in use by {}; one app test at a time runs in it on this machine, so run this test again when that one has ended",
                if by.is_empty() {
                    "a test that just started"
                } else {
                    &by
                }
            )));
        }
        Err(fs::TryLockError::Error(error)) => return Err(failed(error)),
    }
    file.set_len(0).map_err(failed)?;
    file.write_all(holder.as_bytes()).map_err(failed)
}

#[inline]
pub fn hold(tools: &Tools<'_>, udid: &str, holder: &str) -> Result<File, Failure> {
    let path = path(tools, udid)?;
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .map_err(|error| broken(&path, &error))?;
    take(&file, &path, udid, holder)?;
    Ok(file)
}
