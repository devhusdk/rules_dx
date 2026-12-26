use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FOLDER_IN_THE_WAY: &str = "; rename or remove the folder with this name";
const NO_PERMISSION: &str = "; give your user permission to read it";

#[derive(Debug, thiserror::Error)]
pub enum PathIoError {
    #[error("cannot create {}: {source}", path.display())]
    Create { path: PathBuf, source: io::Error },
    #[error("cannot list {}: {}", path.display(), list_reason(source))]
    List { path: PathBuf, source: io::Error },
    #[error("cannot read {}: {}", path.display(), read_reason(path, source))]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot write {}: {source}", path.display())]
    Write { path: PathBuf, source: io::Error },
}

impl PathIoError {
    #[must_use]
    #[inline]
    pub fn path(&self) -> &Path {
        match *self {
            Self::Read { ref path, .. }
            | Self::Write { ref path, .. }
            | Self::List { ref path, .. }
            | Self::Create { ref path, .. } => path,
        }
    }

    #[must_use]
    #[inline]
    pub fn io_error(&self) -> &io::Error {
        match *self {
            Self::Read { ref source, .. }
            | Self::Write { ref source, .. }
            | Self::List { ref source, .. }
            | Self::Create { ref source, .. } => source,
        }
    }
}

impl From<PathIoError> for io::Error {
    #[inline]
    fn from(error: PathIoError) -> Self {
        Self::new(error.io_error().kind(), error)
    }
}

#[inline]
pub fn if_exists<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[inline]
pub fn read_file_if_exists(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Err(_) if path.is_dir() => Ok(None),
        result => if_exists(result),
    }
}

#[must_use]
#[inline]
pub fn read_reason(path: &Path, error: &io::Error) -> String {
    let action = match error.kind() {
        io::ErrorKind::IsADirectory => FOLDER_IN_THE_WAY,
        io::ErrorKind::PermissionDenied if path.is_dir() => FOLDER_IN_THE_WAY,
        io::ErrorKind::PermissionDenied => NO_PERMISSION,
        io::ErrorKind::InvalidData => "; save it as UTF-8",
        _ => "",
    };
    with_action(error, action)
}

#[must_use]
#[inline]
pub fn list_reason(error: &io::Error) -> String {
    let action = match error.kind() {
        io::ErrorKind::PermissionDenied => NO_PERMISSION,
        _ => "",
    };
    with_action(error, action)
}

fn with_action(error: &io::Error, action: &str) -> String {
    if error.get_ref().is_some() {
        error.to_string()
    } else {
        format!("{error}{action}")
    }
}

#[inline]
pub fn read(path: &Path) -> Result<Vec<u8>, PathIoError> {
    fs::read(path).map_err(|source| PathIoError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[inline]
pub fn read_to_string(path: &Path) -> Result<String, PathIoError> {
    fs::read_to_string(path).map_err(|source| PathIoError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[inline]
pub fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>, PathIoError> {
    if_exists(fs::read(path)).map_err(|source| PathIoError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[inline]
pub fn read_to_string_if_exists(path: &Path) -> Result<Option<String>, PathIoError> {
    if_exists(fs::read_to_string(path)).map_err(|source| PathIoError::Read {
        path: path.to_path_buf(),
        source,
    })
}

#[inline]
pub fn write_scratch(path: &Path, content: &[u8]) -> Result<(), PathIoError> {
    crate::write_scratch(path, content).map_err(|source| PathIoError::Write {
        path: path.to_path_buf(),
        source,
    })
}

#[inline]
pub fn create_dir_all(path: &Path) -> Result<(), PathIoError> {
    fs::create_dir_all(path).map_err(|source| PathIoError::Create {
        path: path.to_path_buf(),
        source,
    })
}

#[inline]
pub fn read_dir(path: &Path) -> Result<Vec<PathBuf>, PathIoError> {
    let list = |source| PathIoError::List {
        path: path.to_path_buf(),
        source,
    };
    let mut paths = fs::read_dir(path)
        .map_err(list)?
        .map(|result| result.map(|entry| entry.path()).map_err(list))
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
#[path = "path_io_tests.rs"]
mod tests;
