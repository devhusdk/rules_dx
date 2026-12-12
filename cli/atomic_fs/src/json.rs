use crate::path_io::{self, PathIoError};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum JsonError {
    #[error(transparent)]
    Io(#[from] PathIoError),
    #[error("{} is not valid JSON: {source}", path.display())]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("cannot encode {}: {source}", path.display())]
    Encode {
        path: PathBuf,
        source: serde_json::Error,
    },
}

#[inline]
pub fn render_json<T>(value: &T) -> Result<String, serde_json::Error>
where
    T: serde::Serialize + ?Sized,
{
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    Ok(text)
}

#[inline]
pub fn read_json_bytes<T>(path: &Path) -> Result<(Vec<u8>, T), JsonError>
where
    T: serde::de::DeserializeOwned,
{
    let bytes = path_io::read(path)?;
    let value = serde_json::from_slice(&bytes).map_err(|source| JsonError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    Ok((bytes, value))
}

#[inline]
pub fn read_json<T>(path: &Path) -> Result<T, JsonError>
where
    T: serde::de::DeserializeOwned,
{
    read_json_bytes(path).map(|(_, value)| value)
}

#[inline]
pub fn write_json<T>(path: &Path, value: &T) -> Result<(), JsonError>
where
    T: serde::Serialize + ?Sized,
{
    let text = render_json(value).map_err(|source| JsonError::Encode {
        path: path.to_path_buf(),
        source,
    })?;
    crate::write_atomic(path, text.as_bytes()).map_err(|source| {
        JsonError::Io(PathIoError::Write {
            path: path.to_path_buf(),
            source,
        })
    })
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod tests;
