use core::time::Duration;
use std::fs::OpenOptions;
use std::fs::TryLockError;
use std::path::Path;

#[must_use]
#[track_caller]
#[inline]
pub fn alive_lock_held(lock: &Path) -> bool {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap_or_else(|error| panic!("open {}: {error}", lock.display()));
    match file.try_lock() {
        Ok(()) => false,
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(error)) => {
            panic!("lock probe {}: {error}", lock.display())
        }
    }
}

#[track_caller]
#[inline]
pub fn assert_alive_lock_released(lock: &Path) {
    assert!(lock.exists(), "the probe never armed: {}", lock.display());
    if let Err(error) = dx_test_wait::lock_free(lock, Duration::from_secs(10)) {
        panic!("an owned process survived: {error}");
    }
}

#[track_caller]
#[inline]
pub fn assert_still_held(lock: &Path) {
    wait_armed(lock);
    assert!(
        alive_lock_held(lock),
        "the detached server died with the run: {}",
        lock.display()
    );
}

#[track_caller]
#[inline]
pub fn wait_armed(lock: &Path) {
    if let Err(error) = dx_test_wait::path_appears(lock, Duration::from_secs(10)) {
        panic!("probe never armed: {error}");
    }
}
