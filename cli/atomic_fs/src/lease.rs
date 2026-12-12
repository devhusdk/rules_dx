use core::time::Duration;
use dx_path::state;
#[cfg(test)]
use std::env;
use std::fs;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::process;
use std::thread;
use std::time;

pub const LEASES_DIR_NAME: &str = state::LEASES;

pub const LEASE_FILE_SUFFIX: &str = ".lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GenerationUse {
    Environment,
    Generated,
}

impl GenerationUse {
    #[must_use]
    #[inline]
    pub const fn dir_name(self) -> &'static str {
        match self {
            Self::Environment => state::ENVIRONMENTS,
            Self::Generated => state::GENERATED,
        }
    }

    #[must_use]
    #[inline]
    pub fn parse(kind: &str) -> Option<Self> {
        [Self::Environment, Self::Generated]
            .into_iter()
            .find(|candidate| candidate.dir_name() == kind)
    }
}

#[derive(Debug)]
pub struct SharedLease {
    file: File,
}

impl SharedLease {
    #[must_use]
    #[inline]
    pub fn into_file(self) -> File {
        self.file
    }
}

#[derive(Debug)]
pub struct ExclusiveLease {
    file: File,
}

impl ExclusiveLease {
    #[must_use]
    #[inline]
    pub fn into_file(self) -> File {
        self.file
    }
}

#[inline]
pub fn lease_path(root: &Path, kind: GenerationUse, hex: &str) -> io::Result<PathBuf> {
    if !dx_digest::is_sha256_hex(hex) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing to lease {hex:?}: want 64 lowercase hex chars"),
        ));
    }
    Ok(root
        .join(LEASES_DIR_NAME)
        .join(kind.dir_name())
        .join(format!("{hex}{LEASE_FILE_SUFFIX}")))
}

fn with_path(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn open_lease_file(path: &Path) -> io::Result<File> {
    open_lock_file(path, true)
}

fn busy(path: &Path) -> io::Error {
    with_path(path, &io::Error::from(io::ErrorKind::WouldBlock))
}

#[inline]
pub fn acquire_shared(
    root: &Path,
    kind: GenerationUse,
    hex: &str,
    timeout: Duration,
) -> io::Result<SharedLease> {
    acquire_shared_at(&lease_path(root, kind, hex)?, timeout)
}

#[inline]
pub fn acquire_shared_at(path: &Path, timeout: Duration) -> io::Result<SharedLease> {
    let file = open_lease_file(path)?;
    let start = time::Instant::now();
    loop {
        match file.try_lock_shared() {
            Ok(()) => return Ok(SharedLease { file }),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed() >= timeout {
                    return Err(busy(path));
                }
                thread::sleep(super::LOCK_POLL);
            }
            Err(fs::TryLockError::Error(other)) => return Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 1381
        }
    }
}

#[inline]
pub fn try_acquire_exclusive(
    root: &Path,
    kind: GenerationUse,
    hex: &str,
) -> io::Result<Option<ExclusiveLease>> {
    let path = lease_path(root, kind, hex)?;
    let file = open_lease_file(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(ExclusiveLease { file })),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(other)) => Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 1381
    }
}

fn open_lock_file(path: &Path, create: bool) -> io::Result<File> {
    if create && let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| with_path(parent, &error))?;
    } // LCOV_EXCL_LINE - reason: lease paths always carry a parent, issue: 1381
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)
        .map_err(|error| with_path(path, &error))
}

#[inline]
pub fn try_lock_file(path: &Path, create: bool) -> io::Result<Option<File>> {
    let file = open_lock_file(path, create)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(other)) => Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 1381
    }
}

#[inline]
pub fn try_lock_file_shared(path: &Path, create: bool) -> io::Result<Option<File>> {
    let file = open_lock_file(path, create)?;
    match file.try_lock_shared() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(other)) => Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 1381
    }
}

#[inline]
pub fn acquire_exclusive_at(path: &Path, timeout: Duration) -> io::Result<ExclusiveLease> {
    let file = open_lease_file(path)?;
    match super::lock_exclusive(&file, timeout) {
        Ok(()) => Ok(ExclusiveLease { file }),
        Err(fs::TryLockError::WouldBlock) => Err(busy(path)),
        Err(fs::TryLockError::Error(other)) => Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 2040
    }
}

#[inline]
pub fn shared_held(root: &Path, kind: GenerationUse, hex: &str) -> io::Result<bool> {
    Ok(try_acquire_exclusive(root, kind, hex)?.is_none())
}

#[cfg(test)]
#[path = "lease_tests.rs"]
mod tests;
