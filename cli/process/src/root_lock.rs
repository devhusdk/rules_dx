#[cfg(test)]
#[path = "root_lock_tests.rs"]
mod root_lock_tests;
use crate::{BazelHead, Runner};
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

/// Root lock.
pub const ROOT_LOCK: &str = "MODULE.bazel.lock";

/// Root module.
pub const ROOT_MODULE: &str = "MODULE.bazel";

/// Crate digest check.
pub const CRATE_DIGEST_CHECK: &str = "--repo_env=CARGO_BAZEL_DIGEST_CHECK=1";

/// Root lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootLock {
    /// Absent.
    Absent,
    /// Rewritten.
    Rewritten,
    /// Unchanged.
    Unchanged,
}

/// Freshness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Absent.
    Absent,
    /// Current.
    Current,
    /// Stale.
    /// Stale.
    /// Stale.
    /// Stale.
    /// Stale.
    /// Stale.
    /// Stale.
    Stale { code: i32 },
}

/// Tidiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tidiness {
    /// Absent.
    Absent,
    /// Tidied.
    Tidied,
    /// Tidy.
    Tidy,
    /// Untidy.
    Untidy,
}

/// Refresh error.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RefreshError {
    /// Exited.
    /// Exited.
    /// Exited.
    /// Exited.
    /// Exited.
    /// Exited.
    /// Exited.
    #[error("`{argv}` exited {code}")]
    Exited { argv: String, code: i32 },
    /// Read.
    /// Read.
    /// Read.
    /// Read.
    /// Read.
    /// Read.
    /// Read.
    #[error("cannot read {path}: {message}")]
    Read { path: String, message: String },
    /// Restore.
    /// Restore.
    /// Restore.
    /// Restore.
    /// Restore.
    /// Restore.
    /// Restore.
    #[error("cannot restore {path}: {message}")]
    Restore { path: String, message: String },
    /// Signaled.
    /// Signaled.
    /// Signaled.
    /// Signaled.
    /// Signaled.
    /// Signaled.
    /// Signaled.
    #[error("`{argv}` was stopped by a signal")]
    Signaled { argv: String },
    /// Spawn.
    /// Spawn.
    /// Spawn.
    /// Spawn.
    /// Spawn.
    /// Spawn.
    /// Spawn.
    #[error("cannot run `{argv}`: {message}")]
    Spawn { argv: String, message: String },
}

/// Argv.
#[must_use]
#[inline]
pub fn argv(head: &BazelHead) -> Vec<String> {
    mod_deps(head, "update")
}

fn mod_deps(head: &BazelHead, mode: &str) -> Vec<String> {
    let mut argv = head.argv("mod");
    argv.extend(["deps".to_owned(), format!("--lockfile_mode={mode}")]);
    argv
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, RefreshError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(RefreshError::Read {
            path: path.display().to_string(),
            message: error.to_string(),
        }),
    }
}

/// Refresh.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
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
        Some(0i32) => {}
        Some(code) => return Err(RefreshError::Exited { argv: joined, code }),
        None => return Err(RefreshError::Signaled { argv: joined }),
    }
    Ok(if read(&path)?.as_deref() == Some(before.as_slice()) {
        RootLock::Unchanged
    } else {
        RootLock::Rewritten
    })
}

/// Check.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<Freshness, RefreshError> {
    freshness(runner, workspace, &mod_deps(head, "error"))
}

/// Crate digests.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn crate_digests(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
) -> Result<Freshness, RefreshError> {
    let mut argv = mod_deps(head, "error");
    argv.push(CRATE_DIGEST_CHECK.to_owned());
    freshness(runner, workspace, &argv)
}

fn freshness(
    runner: &dyn Runner,
    workspace: &Path,
    argv: &[String],
) -> Result<Freshness, RefreshError> {
    if read(&workspace.join(ROOT_LOCK))?.is_none() {
        return Ok(Freshness::Absent);
    }
    let joined = argv.join(" ");
    let status = runner
        .run(argv, workspace, &[])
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

fn module_files(workspace: &Path) -> Result<Vec<PathBuf>, RefreshError> {
    let root = workspace.join(ROOT_MODULE);
    let Some(bytes) = read(&root)? else {
        return Ok(Vec::new());
    };
    let text = String::from_utf8_lossy(&bytes);
    let read_include = |label: &str| {
        let rel = dx_module_bazel::label_path(label)?;
        let path = workspace.join(&rel);
        read(&path)
            .map_err(|error| error.to_string())?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .ok_or_else(|| format!("{rel} does not exist"))
    };
    let files =
        dx_module_bazel::load_with_includes_labeled(&text, &read_include).map_err(|error| {
            RefreshError::Read {
                path: root.display().to_string(),
                message: error.to_string(),
            }
        })?;
    let mut paths = vec![root];
    for label in files.iter().filter_map(|(label, _)| label.as_deref()) {
        let rel = dx_module_bazel::label_path(label).map_err(|message| RefreshError::Read {
            path: label.to_owned(),
            message,
        })?;
        paths.push(workspace.join(rel));
    }
    Ok(paths)
}

/// Tidy.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn tidy(
    runner: &dyn Runner,
    workspace: &Path,
    head: &BazelHead,
    apply: bool,
) -> Result<Tidiness, RefreshError> {
    let mut before = Vec::new();
    for path in module_files(workspace)? {
        if let Some(bytes) = read(&path)? {
            before.push((path, bytes));
        }
    }
    if before.is_empty() {
        return Ok(Tidiness::Absent);
    }
    let mut argv = head.argv("mod");
    argv.extend([
        "tidy".to_owned(),
        format!("--lockfile_mode={}", if apply { "update" } else { "error" }),
    ]);
    let joined = argv.join(" ");
    let ran = runner.run(&argv, workspace, &[]);
    let keep = apply && matches!(&ran, Ok(status) if status.code == Some(0i32));
    let mut changed = false;
    for (path, bytes) in &before {
        if read(path)?.as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        changed = true;
        if !keep {
            fs::write(path, bytes).map_err(|error| RefreshError::Restore {
                path: path.display().to_string(),
                message: error.to_string(),
            })?;
        }
    }
    let status = ran.map_err(|error| RefreshError::Spawn {
        argv: joined.clone(),
        message: error.to_string(),
    })?;
    match status.code {
        Some(0) if !changed => Ok(Tidiness::Tidy),
        Some(0) if apply => Ok(Tidiness::Tidied),
        Some(0) => Ok(Tidiness::Untidy),
        Some(code) => Err(RefreshError::Exited { argv: joined, code }),
        None => Err(RefreshError::Signaled { argv: joined }),
    }
}
