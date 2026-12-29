pub mod commit;
pub mod json;
pub mod lease;
pub mod path_io;

use core::time::Duration;
use std::fs::{self, File};
#[cfg(test)]
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

pub use dx_atomic_fs_core::{
    EntryKind, LeafError, PointerKind, StagedFile, classify, copy_atomic, copy_scratch,
    create_pointer, discard_dir, discard_file, follow_link, followed, holds, is_staging_sibling,
    link_leaf, managed, remove_stale_staging, replace_pointer, skip_flushes, write_dx_file,
    write_dx_files, write_hint, write_scratch, write_user_file, write_user_files,
};

pub const LOCK_POLL: Duration = Duration::from_millis(50);

#[inline]
pub fn lock_exclusive(file: &File, timeout: Duration) -> Result<(), fs::TryLockError> {
    lock_exclusive_waiting(file, timeout, &mut || {})
}

fn lock_exclusive_waiting(
    file: &File,
    timeout: Duration,
    on_wait: &mut dyn FnMut(),
) -> Result<(), fs::TryLockError> {
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed() >= timeout {
                    return Err(fs::TryLockError::WouldBlock);
                }
                on_wait();
                thread::sleep(LOCK_POLL);
            }
            Err(other) => return Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 1381
        }
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
