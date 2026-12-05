#[cfg(unix)]
use crate::fs;
#[cfg(unix)]
use crate::process;
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
use crate::spawn;
use std::fs::File;
use std::path::Path;
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
use std::process::Command;

/// The `watch_parent` function.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
#[inline]
pub fn watch_parent(command: &mut Command) {
    spawn::die_with_parent(command, process::SIGTERM);
}

/// The `server_idle` function.
#[cfg(unix)]
#[must_use]
#[inline]
pub fn server_idle(lock: &Path) -> Option<bool> {
    use std::os::unix::fs::MetadataExt as _;
    let file = File::open(lock).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != process::user_id() {
        return None;
    }
    fs::write_locked(&file).ok().map(|busy| !busy)
}

/// The `server_idle` function.
#[cfg(windows)]
#[must_use]
#[inline]
pub fn server_idle(lock: &Path) -> Option<bool> {
    use std::fs::TryLockError;
    let file = File::open(lock).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    match file.try_lock() {
        Ok(()) => file.unlock().ok().map(|()| true),
        Err(TryLockError::WouldBlock) => Some(false),
        Err(TryLockError::Error(_)) => None,
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod host_tests;
