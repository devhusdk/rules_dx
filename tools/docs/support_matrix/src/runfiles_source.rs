use core::fmt;

use crate::{Source, SupportMatrixError};
use dx_atomic_fs::path_io;

pub struct RunfilesSource {
    resolver: dx_path_resolve::Resolver,
}

impl fmt::Debug for RunfilesSource {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunfilesSource").finish_non_exhaustive()
    }
}

impl RunfilesSource {
    #[inline]
    pub fn create() -> Result<Self, SupportMatrixError> {
        dx_path_resolve::Resolver::for_process()
            .map(|resolver| Self { resolver })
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
        let Ok(found) = self.resolver.lookup(&key) else {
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
