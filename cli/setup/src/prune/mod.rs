//! Prunes setup records and generations that nothing selects.

pub mod apply;
pub mod hold;
pub mod inventory;
pub mod live;
pub mod planning;
pub mod records;

use std::path::PathBuf;

use dx_atomic_fs::commit::busy_message;

/// Failure to prune a workspace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// Another process holds the setup lock.
    #[error("{}", busy_message(path, holder.as_deref()))]
    Busy {
        /// Lock file that is held.
        path: PathBuf,
        /// Description of the process that holds it.
        holder: Option<String>,
    },
    /// The current selection is not a valid setup record.
    #[error("invalid current selection: {reason}")]
    CurrentInvalid {
        /// What is wrong with the selection.
        reason: String,
    },
    /// A setup record could not be written.
    #[error("install failed: {reason}")]
    Install {
        /// Why the install failed.
        reason: String,
    },
    /// The setup lock could not be taken.
    #[error("cannot lock {path:?}: {reason}", path = path.display())]
    LockFailed {
        /// Lock file that failed.
        path: PathBuf,
        /// Why locking failed.
        reason: String,
    },
    /// The workspace root is missing or not a directory.
    #[error("invalid workspace root {path:?}: missing or not a directory", path = path.display())]
    WorkspaceRoot {
        /// The rejected root.
        path: PathBuf,
    },
}

#[cfg(test)]
mod fixtures;
