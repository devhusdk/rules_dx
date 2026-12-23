#[cfg(test)]
#[path = "owned_dir_tests.rs"]
mod tests;

use crate::procs;
use dx_atomic_fs::lease;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process;

const OWNER_LOCK: &str = "owner.lock";

#[derive(Debug)]
pub struct OwnedDir {
    owner: Option<File>,
    dir: tempfile::TempDir,
}

impl OwnedDir {
    #[inline]
    pub fn close(self) -> io::Result<()> {
        drop(self.owner);
        match self.dir.close() {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    #[inline]
    pub fn create(base: &Path, kind: &str) -> io::Result<Self> {
        remove_abandoned(base, kind);
        let dir = tempfile::Builder::new()
            .prefix(&format!("{kind}-{}-", process::id()))
            .tempdir_in(base)?;
        let owner = lease::try_lock_file(&dir.path().join(OWNER_LOCK), true)
            .ok()
            .flatten();
        Ok(Self { owner, dir })
    }

    #[must_use]
    #[inline]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

fn owner_pid(name: &str, kind: &str) -> Option<u32> {
    let (pid, suffix) = name
        .strip_prefix(kind)?
        .strip_prefix('-')?
        .split_once('-')?;
    if suffix.is_empty() || !pid.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

fn remove_abandoned(base: &Path, kind: &str) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|text| owner_pid(text, kind)) else {
            continue;
        };
        if procs::pid_alive(pid) {
            continue;
        }
        let path = entry.path();
        if let Ok(Some(lock)) = lease::try_lock_file(&path.join(OWNER_LOCK), false) {
            drop(lock);
            dx_atomic_fs::discard_dir(&path);
        }
    }
}
