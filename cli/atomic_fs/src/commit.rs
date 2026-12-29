use core::time::Duration;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use super::managed::{
    EntryKind, PointerKind, classify, create_pointer, publish_pointer_with, remove_managed,
};
#[cfg(test)]
use core::cell::Cell;
use core::str;
use dx_path::state;
use std::env;
use std::fs;
use std::process;

pub const COMMIT_LOCK_FILE_NAME: &str = state::COMMIT_LOCK;

pub const COMMIT_HOLDER_FILE_NAME: &str = state::COMMIT_LOCK_HOLDER;

pub const DEFAULT_COMMIT_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LockError {
    #[error("{}", busy_message(path, holder.as_deref()))]
    Busy {
        holder: Option<String>,
        path: PathBuf,
    },
    #[error("cannot lock {}: {reason}", path.display())]
    LockFailed { path: PathBuf, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    #[error("refusing foreign state at {}: {reason}", path.display())]
    Foreign { path: PathBuf, reason: String },
    #[error("commit failed: {reason}")]
    Install { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedRoot {
    dir: PathBuf,
}

#[derive(Debug)]
pub struct CommitLock {
    file: File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerSwap {
    pub current: PathBuf,
    pub kind: PointerKind,
    pub stage: PathBuf,
    pub target: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeSwap {
    pub current: PathBuf,
    pub retired: PathBuf,
    pub stage: PathBuf,
}

impl ManagedRoot {
    #[must_use]
    #[inline]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    #[must_use]
    #[inline]
    pub fn lock_path(&self) -> PathBuf {
        self.dir.join(COMMIT_LOCK_FILE_NAME)
    }

    #[must_use]
    #[inline]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
}

impl CommitLock {
    #[must_use]
    #[inline]
    pub fn into_file(self) -> File {
        self.file
    }
}

#[must_use]
#[inline]
pub fn busy_message(path: &Path, holder: Option<&str>) -> String {
    format!(
        "workspace busy: {} holds {}; wait for it to finish, then retry",
        holder.unwrap_or("another dx command"),
        path.display()
    )
}

#[inline]
pub fn acquire_commit_lock(root: &ManagedRoot, timeout: Duration) -> Result<CommitLock, LockError> {
    let path = root.lock_path();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| LockError::LockFailed {
            path: path.clone(),
            reason: format!("cannot open commit lock: {error}"),
        })?;
    match super::lock_exclusive(&file, timeout) {
        Ok(()) => {
            write_holder(root);
            Ok(CommitLock { file })
        }
        Err(fs::TryLockError::WouldBlock) => Err(LockError::Busy {
            holder: read_holder(root),
            path,
        }),
        // LCOV_EXCL_START - reason: non-contention lock error, issue: 1381
        Err(error) => Err(LockError::LockFailed {
            path,
            reason: format!("cannot lock commit lock: {error}"),
        }),
        // LCOV_EXCL_STOP - reason: end non-contention lock error, issue: 1381
    }
}

fn write_holder(root: &ManagedRoot) {
    let command = env::args_os()
        .nth(1)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let text = format!("dx {command} (pid {})", process::id());
    crate::write_hint(root.dir().join(COMMIT_HOLDER_FILE_NAME), text);
}

fn read_holder(root: &ManagedRoot) -> Option<String> {
    let mut bytes = fs::read(root.dir().join(COMMIT_HOLDER_FILE_NAME)).ok()?;
    bytes.truncate(200);
    let text = match str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) => str::from_utf8(bytes.get(..error.valid_up_to())?).ok()?,
    };
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

#[inline]
pub fn clear_stale_stage(stage: &Path) -> Result<(), CommitError> {
    match fs::symlink_metadata(stage) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && !under_a_file(stage) => Ok(()),
        Err(error) => Err(CommitError::Install {
            reason: format!("cannot inspect stale {}: {error}", stage.display()),
        }),
        Ok(meta) => {
            if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
                return Err(CommitError::Foreign {
                    path: stage.to_path_buf(),
                    reason: format!(
                        "stale {} is a directory; refusing to adopt foreign state",
                        stage.display()
                    ),
                });
            }
            remove_managed(stage).map_err(|error| CommitError::Install {
                reason: format!("cannot clear stale {}: {error}", stage.display()),
            })
        }
    }
}

fn under_a_file(path: &Path) -> bool {
    path.ancestors().skip(1).any(Path::is_file)
}

#[inline]
pub fn publish_pointer_swap(swap: &PointerSwap) -> Result<(), CommitError> {
    publish_pointer_swap_with(swap, cfg!(windows), &|from, to| fs::rename(from, to))
}

fn publish_pointer_swap_with(
    swap: &PointerSwap,
    clear_directory_link: bool,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), CommitError> {
    clear_stale_stage(&swap.stage)?;
    create_pointer(&swap.target, &swap.stage, swap.kind).map_err(|error| CommitError::Install {
        reason: format!("cannot stage {}: {error}", swap.stage.display()),
    })?;
    let prior = present(&swap.current);
    publish_pointer_with(
        &swap.stage,
        &swap.current,
        swap.kind,
        clear_directory_link,
        rename,
    )
    .map_err(|error| {
        let outcome = match (prior, present(&swap.current)) {
            (true, true) => "; the prior pointer is preserved",
            (true, false) => "; no pointer is there now, run the command again",
            (false, _) => "",
        };
        CommitError::Install {
            reason: format!(
                "cannot publish {}: {error}{outcome}",
                swap.current.display()
            ),
        }
    })
}

fn present(path: &Path) -> bool {
    classify(path).is_ok_and(|kind| kind != EntryKind::Missing)
}

#[inline]
pub fn recover_tree_swap(swap: &TreeSwap) -> Result<(), CommitError> {
    if !present(&swap.retired) || present(&swap.current) {
        return Ok(());
    }
    fs::rename(&swap.retired, &swap.current).map_err(|error| CommitError::Install {
        reason: format!("cannot restore interrupted tree: {error}"),
    })
}

#[inline]
pub fn publish_tree_swap(swap: &TreeSwap) -> Result<(), CommitError> {
    recover_tree_swap(swap)?;
    crate::discard_dir(&swap.retired);
    publish_tree_swap_with(swap, &|from, to| fs::rename(from, to))?;
    crate::discard_dir(&swap.retired);
    Ok(())
}

fn publish_tree_swap_with(
    swap: &TreeSwap,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), CommitError> {
    let retired = present(&swap.current);
    if retired {
        rename(&swap.current, &swap.retired).map_err(|error| CommitError::Install {
            reason: format!("cannot retire current tree: {error}"),
        })?;
    }
    if let Err(error) = rename(&swap.stage, &swap.current) {
        let reason = match retired.then(|| rename(&swap.retired, &swap.current)) {
            Some(Err(e2)) => {
                format!("cannot publish staged tree: {error}; cannot restore previous tree: {e2}")
            }
            _ => format!("cannot publish staged tree: {error}"),
        };
        return Err(CommitError::Install { reason });
    }
    Ok(())
}

#[cfg(test)]
#[path = "commit_tests.rs"]
mod tests;
