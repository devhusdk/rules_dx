pub mod apply;
pub mod hold;
pub mod inventory;
pub mod live;
pub mod planning;
pub mod records;

use std::path::PathBuf;

use dx_atomic_fs::commit::busy_message;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("{}", busy_message(path, holder.as_deref()))]
    Busy {
        holder: Option<String>,
        path: PathBuf,
    },
    #[error("invalid current selection: {reason}")]
    CurrentInvalid { reason: String },
    #[error("install failed: {reason}")]
    Install { reason: String },
    #[error("cannot lock {path:?}: {reason}", path = path.display())]
    LockFailed { path: PathBuf, reason: String },
    #[error("invalid workspace root {path:?}: missing or not a directory", path = path.display())]
    WorkspaceRoot { path: PathBuf },
}

#[cfg(test)]
mod fixtures;
