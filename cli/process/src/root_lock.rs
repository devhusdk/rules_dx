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
    mod_deps(head, "update")
}

fn mod_deps(head: &BazelHead, mode: &str) -> Vec<String> {
    let mut argv = head.argv("mod");
    argv.extend(["deps".to_owned(), format!("--lockfile_mode={mode}")]);
    argv
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    Absent,
    Current,
    Stale { code: i32 },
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
) -> Result<Freshness, RefreshError> {
    if read(&workspace.join(ROOT_LOCK))?.is_none() {
        return Ok(Freshness::Absent);
    }
    let argv = mod_deps(head, "error");
    let joined = argv.join(" ");
    let status = runner
        .run(&argv, workspace, &[])
        .map_err(|error| RefreshError::Spawn {
            argv: joined.clone(),
            message: error.to_string(),
        })?;
    match status.code {
        Some(0) => Ok(Freshness::Current),
        Some(code) => Ok(Freshness::Stale { code }),
        None => Err(RefreshError::Signaled { argv: joined }),
    }
}

#[cfg(test)]
#[path = "root_lock_tests.rs"]
mod root_lock_tests;
