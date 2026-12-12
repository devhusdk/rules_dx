use core::fmt;
use std::{env, io};

use crate::{Source, SupportMatrixError};
use dx_atomic_fs::path_io;

pub struct RunfilesSource {
    resolver: dx_path::Resolver,
}

fn open_runfiles() -> io::Result<dx_path::Resolver> {
    let resolved = dx_path::Resolver::for_environment();
    if env::var_os("RUNFILES_MANIFEST_FILE").is_some_and(|value| !value.is_empty()) {
        return resolved;
    }
    resolved.or_else(|error| {
        env::current_exe()
            .and_then(|exe| dx_path::Resolver::for_executable(&exe))
            .map_err(|_unlocated| error)
    })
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
        open_runfiles()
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
