use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Path io error.
#[derive(Debug, thiserror::Error)]
pub enum PathIoError {
    /// Create.
    #[error("cannot create {}: {source}", path.display())]
    Create {
        /// Path concerned.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// List.
    #[error("cannot list {}: {source}", path.display())]
    List {
        /// Path concerned.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        /// Path concerned.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Write.
    #[error("cannot write {}: {source}", path.display())]
    Write {
        /// Path concerned.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
}

impl PathIoError {
    /// Path.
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
}

/// Read.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read(path: &Path) -> Result<Vec<u8>, PathIoError> {
    fs::read(path).map_err(|source| PathIoError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Read to string.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn read_to_string(path: &Path) -> Result<String, PathIoError> {
    fs::read_to_string(path).map_err(|source| PathIoError::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// Write scratch.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn write_scratch(path: &Path, content: &[u8]) -> Result<(), PathIoError> {
    crate::write_scratch(path, content).map_err(|source| PathIoError::Write {
        path: path.to_path_buf(),
        source,
    })
}

/// Create dir all.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn create_dir_all(path: &Path) -> Result<(), PathIoError> {
    fs::create_dir_all(path).map_err(|source| PathIoError::Create {
        path: path.to_path_buf(),
        source,
    })
}

/// Read dir.
///
/// # Errors
///
/// Returns an error when the operation fails.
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
mod tests {
    use super::*;

    #[test]
    fn errors_keep_the_path_and_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.txt");
        let error = read_to_string(&missing).expect_err("missing file");
        assert_eq!(error.path(), missing);
        assert!(
            matches!(error, PathIoError::Read { ref source, .. } if source.kind() == io::ErrorKind::NotFound)
        );
        assert!(error.to_string().starts_with("cannot read "), "{error}");
        assert!(error.to_string().contains("missing.txt"), "{error}");
        let list_error = read_dir(&missing).expect_err("missing dir");
        assert!(
            list_error.to_string().starts_with("cannot list "),
            "{list_error}"
        );
        let file = dir.path().join("file");
        write_scratch(&file, b"x").expect("write file");
        let create_error = create_dir_all(&file.join("sub")).expect_err("dir under a file");
        assert_eq!(create_error.path(), file.join("sub"));
        assert!(
            create_error.to_string().starts_with("cannot create "),
            "{create_error}"
        );
    }

    #[test]
    fn write_then_read_round_trips_and_lists_sorted() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_scratch(&dir.path().join("b"), b"two").expect("write b");
        write_scratch(&dir.path().join("a"), b"one").expect("write a");
        assert_eq!(read(&dir.path().join("b")).expect("read"), b"two");
        let names: Vec<_> = read_dir(dir.path())
            .expect("list")
            .iter()
            .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
            .collect();
        assert_eq!(names, ["a", "b"]);
    }
}
