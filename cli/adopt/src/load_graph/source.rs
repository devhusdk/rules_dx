use crate::families::{self, Listed};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::str;
use core::time::Duration;
use dx_error::DxError;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

pub(super) const RACY_WINDOW: Duration = Duration::from_secs(2);

pub(super) type Stamp = (u64, SystemTime);

pub(super) type CachedFiles = BTreeMap<PathBuf, (Stamp, Arc<[u8]>)>;

/// Whether a file last modified at `modified` is racy: an edit of the same size within the mtime
/// granularity could leave its size and mtime unchanged, so they cannot vouch for its content.
#[inline]
#[must_use]
pub fn is_racy(modified: SystemTime) -> bool {
    !SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age >= RACY_WINDOW)
}

/// Reads a file, serving repeat reads in this process from memory while its size and mtime hold.
///
/// # Errors
///
/// Returns an error when the file cannot be read.
#[inline]
pub fn read_cached(path: &Path) -> io::Result<Arc<[u8]>> {
    static FILES: OnceLock<Mutex<CachedFiles>> = OnceLock::new();
    let meta = fs::metadata(path)?;
    if meta.is_dir() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let settled = meta.modified().ok().filter(|modified| !is_racy(*modified));
    let Some(modified) = settled else {
        return fs::read(path).map(Arc::from);
    };
    let key: Stamp = (meta.len(), modified);
    let files = FILES.get_or_init(Mutex::default);
    let hit = files.lock().ok().and_then(|held| {
        held.get(path)
            .filter(|entry| entry.0 == key)
            .map(|entry| Arc::clone(&entry.1))
    });
    if let Some(bytes) = hit {
        return Ok(bytes);
    }
    let bytes: Arc<[u8]> = Arc::from(fs::read(path)?);
    if let Ok(mut held) = files.lock() {
        drop(held.insert(path.to_path_buf(), (key, Arc::clone(&bytes))));
    }
    Ok(bytes)
}

pub(super) fn read(workspace: &Path, rel: &str) -> Result<Option<String>, DxError> {
    let decoded = read_cached(&workspace.join(rel)).and_then(|bytes| {
        str::from_utf8(&bytes).map(str::to_owned).map_err(|_utf8| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "stream did not contain valid UTF-8",
            )
        })
    });
    match decoded {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::IsADirectory => Ok(None),
        Err(error) => Err(DxError::infra(format!("cannot read {rel}: {error}"))),
    }
}

/// Read bazelignore.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_bazelignore(workspace: &Path) -> Result<Vec<String>, DxError> {
    let Some(text) = read(workspace, ".bazelignore")? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("./").unwrap_or(line);
        let line = line.trim_end_matches('/');
        if line.is_empty() || line == "." {
            continue;
        }
        out.push(line.to_owned());
    }
    Ok(out)
}

pub(super) fn is_ignored(rel: &str, ignores: &[String]) -> bool {
    ignores.iter().any(|prefix| {
        rel == prefix
            || rel
                .strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Walk workspace. Inside a [`crate::FileSnapshot`] the listing is taken once per root.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn walk_workspace(
    workspace: &Path,
    skip: &[&str],
    mut visit: impl FnMut(&str, &str, &str) -> bool,
) -> Result<(), DxError> {
    let listed = families::snapshot_walk(workspace, skip, || list_workspace(workspace, skip))?;
    for file in listed.iter() {
        if visit(&file.name, &file.rel, &file.dir) {
            break;
        }
    }
    Ok(())
}

pub(super) fn list_workspace(workspace: &Path, skip: &[&str]) -> Result<Vec<Listed>, DxError> {
    let ignores = read_bazelignore(workspace)?;
    let mut listed = Vec::new();
    let mut dirs: Vec<String> = vec![String::new()];
    while let Some(dir) = dirs.pop() {
        let shown = if dir.is_empty() { "." } else { dir.as_str() };
        let entries = fs::read_dir(workspace.join(&dir))
            .map_err(|error| DxError::infra(format!("cannot read {shown}: {error}")))?;
        for entry in entries {
            let entry =
                entry.map_err(|error| DxError::infra(format!("cannot read {shown}: {error}")))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            let kind = entry
                .file_type()
                .map_err(|error| DxError::infra(format!("cannot read {rel}: {error}")))?;
            if kind.is_dir() {
                if !skip.contains(&name.as_str()) && !is_ignored(&rel, &ignores) {
                    dirs.push(rel);
                }
            } else {
                listed.push(Listed {
                    dir: dir.clone(),
                    name,
                    rel,
                });
            }
        }
    }
    Ok(listed)
}
