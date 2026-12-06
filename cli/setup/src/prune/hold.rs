use core::time::Duration;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::{SetupPair, read_current_pair};
use dx_atomic_fs::commit::{ManagedRoot, acquire_commit_lock};
use dx_atomic_fs::lease::{self, GenerationUse, SharedLease};

use crate::prune::Failure;
use crate::prune::apply::map_lock_error;
use dx_path::state;

/// `HoldError`.
#[derive(Debug, thiserror::Error)]
pub enum HoldError {
    /// A selected generation is not a usable directory.
    #[error("selected generation {path:?} is not usable: {reason}", path = path.display())]
    Generation {
        /// The refused generation path.
        path: PathBuf,
        /// Why the path was refused.
        reason: String,
    },
    /// A generation lease could not be taken.
    #[error("cannot lease .dx/local/{kind}/{hex}: {reason}")]
    Lease {
        /// Hex digest of the generation.
        hex: String,
        /// Generation kind directory.
        kind: &'static str,
        /// Why the lease failed.
        reason: String,
    },
    /// A shared prune failure.
    #[error(transparent)]
    Prune(#[from] Failure),
    /// A generation is being removed by cleanup.
    #[error("generation .dx/local/{kind}/{hex} is being removed; retry after cleanup finishes")]
    Removing {
        /// Hex digest of the generation.
        hex: String,
        /// Generation kind directory.
        kind: &'static str,
    },
}

/// `HeldSelection`.
#[derive(Debug)]
pub struct HeldSelection {
    leases: Vec<SharedLease>,
    pair: SetupPair,
}

impl HeldSelection {
    /// Moves the lease files out so they outlive the selection.
    #[must_use]
    #[inline]
    pub fn into_files(self) -> Vec<File> {
        self.leases
            .into_iter()
            .map(SharedLease::into_file)
            .collect()
    }

    /// Pair.
    #[must_use]
    #[inline]
    pub const fn pair(&self) -> &SetupPair {
        &self.pair
    }
}

/// Hold current.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn hold_current(
    workspace_root: &Path,
    timeout: Duration,
) -> Result<Option<HeldSelection>, HoldError> {
    if !workspace_root.is_dir() {
        return Err(Failure::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        }
        .into());
    }
    let dx_dir = state::local_dir(workspace_root);
    match fs::metadata(&dx_dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(Failure::CurrentInvalid {
                reason: format!("cannot inspect {}: {error}", dx_dir.display()),
            }
            .into());
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(Failure::CurrentInvalid {
                reason: format!("{} is not a directory", dx_dir.display()),
            }
            .into());
        }
        Ok(_) => {}
    }
    let _lock =
        acquire_commit_lock(&ManagedRoot::new(dx_dir.clone()), timeout).map_err(map_lock_error)?;
    let Some(pair) =
        read_current_pair(workspace_root).map_err(|error| Failure::CurrentInvalid {
            reason: error.to_string(),
        })?
    else {
        return Ok(None);
    };
    let mut leases = Vec::with_capacity(2);
    for (kind, hex) in [
        (GenerationUse::Environment, pair.environment.as_str()),
        (GenerationUse::Generated, pair.generated.as_str()),
    ] {
        leases.push(lease_side(&dx_dir, kind, hex)?);
        check_generation_dir(&dx_dir.join(kind.dir_name()).join(hex))?;
    }
    Ok(Some(HeldSelection { leases, pair }))
}

fn lease_side(dx_dir: &Path, kind: GenerationUse, hex: &str) -> Result<SharedLease, HoldError> {
    lease::acquire_shared(dx_dir, kind, hex, Duration::ZERO).map_err(|error| {
        if error.kind() == io::ErrorKind::WouldBlock {
            HoldError::Removing {
                hex: hex.to_owned(),
                kind: kind.dir_name(),
            }
        } else {
            HoldError::Lease {
                hex: hex.to_owned(),
                kind: kind.dir_name(),
                reason: error.to_string(),
            }
        }
    })
}

fn check_generation_dir(path: &Path) -> Result<(), HoldError> {
    let reason = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => return Ok(()),
        Ok(meta) if meta.file_type().is_symlink() => "is a link, not a directory".to_owned(),
        Ok(_) => "is not a directory".to_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => "is missing".to_owned(),
        Err(error) => format!("cannot inspect: {error}"),
    };
    Err(HoldError::Generation {
        path: path.to_path_buf(),
        reason,
    })
}

#[cfg(test)]
#[path = "hold_tests.rs"]
mod hold_tests;
