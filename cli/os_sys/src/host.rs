use std::path::Path;

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
pub fn watch_parent(command: &mut std::process::Command) {
    crate::spawn::die_with_parent(command, crate::process::SIGTERM);
}

#[cfg(unix)]
#[must_use]
pub fn server_idle(lock: &Path) -> Option<bool> {
    use std::os::unix::fs::MetadataExt as _;
    let file = std::fs::File::open(lock).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != crate::process::user_id() {
        return None;
    }
    crate::fs::write_locked(&file).ok().map(|busy| !busy)
}

#[cfg(windows)]
#[must_use]
pub fn server_idle(lock: &Path) -> Option<bool> {
    let file = std::fs::File::open(lock).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    match file.try_lock() {
        Ok(()) => file.unlock().ok().map(|()| true),
        Err(std::fs::TryLockError::WouldBlock) => Some(false),
        Err(std::fs::TryLockError::Error(_)) => None,
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod host_tests;
