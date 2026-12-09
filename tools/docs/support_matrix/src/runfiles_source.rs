use core::fmt;

use crate::{Source, SupportMatrixError};
use dx_atomic_fs::path_io;

/// The `RunfilesSource` struct.
pub struct RunfilesSource {
    runfiles: runfiles::Runfiles,
}

impl fmt::Debug for RunfilesSource {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunfilesSource").finish_non_exhaustive()
    }
}

impl RunfilesSource {
    /// The `create` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn create() -> Result<Self, SupportMatrixError> {
        runfiles::Runfiles::create()
            .map(|runfiles| Self { runfiles })
            .map_err(SupportMatrixError::Runfiles)
    }
}

impl Source for RunfilesSource {
    #[inline]
    fn read(&self, path: &str) -> Result<String, SupportMatrixError> {
        let key = match path.strip_prefix('@') {
            Some(external) => external.replacen('/', "+/", 1),
            None => format!("_main/{path}"),
        };
        let Some(found) = self.runfiles.rlocation(&key) else {
            return Err(SupportMatrixError::NotInRunfiles {
                path: path.to_owned(),
            });
        };
        path_io::read_to_string(&found).map_err(|source| SupportMatrixError::Read {
            path: path.to_owned(),
            source,
        })
    }
}
