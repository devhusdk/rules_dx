use crate::{BazelHead, Runner};
use std::io;
use std::path::Path;

pub const ROOT_LOCK: &str = "MODULE.bazel.lock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootLock {
    Absent,
    Unchanged,
    Rewritten,
}

#[must_use]
pub fn argv(head: &BazelHead) -> Vec<String> {
    let mut argv = head.argv("mod");
    argv.extend(["deps".to_owned(), "--lockfile_mode=update".to_owned()]);
    argv
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RefreshError {
    #[error("cannot read {path}: {message}")]
    Read { path: String, message: String },
    #[error("cannot run `{argv}`: {message}")]
    Spawn { argv: String, message: String },
    #[error("`{argv}` exited {code}")]
    Exited { argv: String, code: i32 },
    #[error("`{argv}` was stopped by a signal")]
    Signaled { argv: String },
    #[error("cannot restore {path}: {message}")]
    Restore { path: String, message: String },
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, RefreshError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(RefreshError::Read {
            path: path.display().to_string(),
            message: error.to_string(),
        }),
    }
}

pub fn refresh(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<RootLock, RefreshError> {
    let path = workspace.join(ROOT_LOCK);
    let Some(before) = read(&path)? else {
        return Ok(RootLock::Absent);
    };
    let argv = argv(head);
    let joined = argv.join(" ");
    let status = runner
        .run(&argv, workspace, &[])
        .map_err(|error| RefreshError::Spawn {
            argv: joined.clone(),
            message: error.to_string(),
        })?;
    match status.code {
        Some(0) => {}
        Some(code) => return Err(RefreshError::Exited { argv: joined, code }),
        None => return Err(RefreshError::Signaled { argv: joined }),
    }
    Ok(if read(&path)?.as_deref() == Some(before.as_slice()) {
        RootLock::Unchanged
    } else {
        RootLock::Rewritten
    })
}

pub fn check(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<RootLock, RefreshError> {
    let path = workspace.join(ROOT_LOCK);
    let Some(kept) = read(&path)? else {
        return Ok(RootLock::Absent);
    };
    let outcome = refresh(runner, workspace, head);
    if read(&path)?.as_deref() != Some(kept.as_slice()) {
        dx_atomic_fs::write_atomic(&path, &kept).map_err(|error| RefreshError::Restore {
            path: path.display().to_string(),
            message: error.to_string(),
        })?;
    }
    outcome
}

#[cfg(test)]
#[path = "root_lock_tests.rs"]
mod root_lock_tests;
