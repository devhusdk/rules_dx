//! Crate root.
use core::fmt;
use flate2 as _;
use std::io::{self, Write as _};
use zip::write::SimpleFileOptions;

/// Raw tar.
pub struct RawTar {
    builder: tar::Builder<Vec<u8>>,
}

impl fmt::Debug for RawTar {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawTar").finish_non_exhaustive()
    }
}

impl Default for RawTar {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl RawTar {
    /// Add dir.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_dir(&mut self, name: &str) -> io::Result<()> {
        self.append(name, tar::EntryType::Directory, None, &[])
    }

    /// Add file.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_file(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.append(name, tar::EntryType::Regular, None, data)
    }

    /// Add symlink.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_symlink(&mut self, name: &str, target: &str) -> io::Result<()> {
        self.append(name, tar::EntryType::Symlink, Some(target), &[])
    }

    fn append(
        &mut self,
        name: &str,
        kind: tar::EntryType,
        link: Option<&str>,
        data: &[u8],
    ) -> io::Result<()> {
        let mut header = tar::Header::new_ustar();
        let field = &mut header.as_old_mut().name;
        if name.len() > field.len() {
            return Err(io::Error::other(format!(
                "tar member name {name:?} exceeds 100 bytes"
            )));
        }
        let Some(slot) = field.get_mut(..name.len()) else {
            return Err(io::Error::other("tar member name field is too short"));
        };
        slot.copy_from_slice(name.as_bytes());
        header.set_entry_type(kind);
        header.set_size(u64::try_from(data.len()).unwrap_or(u64::MAX));
        header.set_mode(if kind == tar::EntryType::Symlink {
            0o777
        } else {
            0o644
        });
        header.set_mtime(0);
        if let Some(target) = link {
            header.set_link_name_literal(target)?;
        }
        header.set_cksum();
        self.builder.append(&header, data)
    }

    /// Finish.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn finish(self) -> io::Result<Vec<u8>> {
        self.builder.into_inner()
    }
    /// New.
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self {
            builder: tar::Builder::new(Vec::new()),
        }
    }
}

/// Raw zip.
pub struct RawZip {
    writer: zip::ZipWriter<io::Cursor<Vec<u8>>>,
}

impl fmt::Debug for RawZip {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawZip").finish_non_exhaustive()
    }
}

impl Default for RawZip {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl RawZip {
    /// Add dir.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_dir(&mut self, name: &str) -> io::Result<()> {
        self.writer
            .add_directory(name, stored())
            .map_err(io::Error::other)
    }

    /// Add dos file.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_dos_file(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.writer
            .start_file(name, stored().system(zip::System::Dos))
            .map_err(io::Error::other)?;
        self.writer.write_all(data)
    }

    /// Add file.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_file(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.writer
            .start_file(name, stored())
            .map_err(io::Error::other)?;
        self.writer.write_all(data)
    }

    /// Add symlink.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_symlink(&mut self, name: &str, target: &str) -> io::Result<()> {
        self.writer
            .add_symlink(name, target, stored())
            .map_err(io::Error::other)
    }

    /// Finish.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn finish(self) -> io::Result<Vec<u8>> {
        Ok(self.writer.finish().map_err(io::Error::other)?.into_inner())
    }
    /// New.
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self {
            writer: zip::ZipWriter::new(io::Cursor::new(Vec::new())),
        }
    }
}

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .system(zip::System::Unix)
}
