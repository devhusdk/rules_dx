use core::fmt;
use std::collections::HashSet;
use std::io::{self, Read, Write};

use crate::{invalid_input, link_target_error, member_name_error};
use zip::write::SimpleFileOptions;

const RECORDSIZE: usize = 20 * 512;
const RECORD_BYTES: u64 = 20 * 512;
const MAX_USTAR_SIZE: u64 = 0o77_777_777_777;

/// Tar writer.
pub struct TarWriter {
    builder: tar::Builder<Vec<u8>>,
    seen: HashSet<String>,
}

impl fmt::Debug for TarWriter {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TarWriter")
            .field("seen", &self.seen)
            .finish_non_exhaustive()
    }
}

impl Default for TarWriter {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl TarWriter {
    /// Add dir.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_dir(&mut self, name: &str, mode: u32) -> io::Result<()> {
        let header = self.header(
            name,
            &format!("{name}/"),
            tar::EntryType::Directory,
            0,
            mode,
        )?;
        self.append(header, &[])
    }

    /// Add file.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_file(&mut self, name: &str, data: &[u8], mode: u32) -> io::Result<()> {
        let header = self.header(
            name,
            name,
            tar::EntryType::Regular,
            u64::try_from(data.len()).unwrap_or(u64::MAX),
            mode,
        )?;
        self.append(header, data)
    }

    /// Add symlink.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_symlink(&mut self, name: &str, target: &str) -> io::Result<()> {
        check_link(name, target)?;
        let mut header = self.header(name, name, tar::EntryType::Symlink, 0, 0o777)?;
        header.set_link_name(target)?;
        self.append(header, &[])
    }

    fn append(&mut self, mut header: tar::Header, data: &[u8]) -> io::Result<()> {
        set_cksum(&mut header)?;
        self.builder.append(&header, data)
    }

    /// Finish.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn finish(self) -> io::Result<Vec<u8>> {
        gzip(&self.finish_tar()?)
    }

    /// Finish tar.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn finish_tar(self) -> io::Result<Vec<u8>> {
        let mut image = self.builder.into_inner()?;
        image.resize(
            image.len().div_ceil(RECORDSIZE).saturating_mul(RECORDSIZE),
            0,
        );
        Ok(image)
    }

    fn header(
        &mut self,
        name: &str,
        path: &str,
        kind: tar::EntryType,
        size: u64,
        mode: u32,
    ) -> io::Result<tar::Header> {
        ustar_header(&mut self.seen, name, path, kind, size, mode)
    }
    /// New.
    #[must_use]
    #[inline]
    pub fn new() -> Self {
        Self {
            builder: tar::Builder::new(Vec::new()),
            seen: HashSet::new(),
        }
    }
}

/// Tar stream.
pub struct TarStream<W: Write> {
    seen: HashSet<String>,
    sink: W,
    written: u64,
}

impl<W: Write> fmt::Debug for TarStream<W> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TarStream")
            .field("written", &self.written)
            .finish_non_exhaustive()
    }
}

impl<W: Write> TarStream<W> {
    /// Add file from.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_file_from<R>(
        &mut self,
        name: &str,
        size: u64,
        reader: &mut R,
        mode: u32,
    ) -> io::Result<()>
    where
        R: Read,
    {
        let mut header = ustar_header(
            &mut self.seen,
            name,
            name,
            tar::EntryType::Regular,
            size,
            mode,
        )?;
        set_cksum(&mut header)?;
        self.sink.write_all(header.as_bytes())?;
        let copied = io::copy(&mut reader.by_ref().take(size), &mut self.sink)?;
        let mut extra = [0u8; 1];
        if copied != size || reader.read(&mut extra)? != 0 {
            return Err(invalid_input(format!(
                "tar member {name:?} did not yield exactly {size} bytes"
            )));
        }
        let padded = size.div_ceil(512).saturating_mul(512);
        self.pad(usize::try_from(padded.saturating_sub(size)).map_err(io::Error::other)?)?;
        self.written = self.written.saturating_add(padded.saturating_add(512));
        Ok(())
    }

    /// Finish.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn finish(mut self) -> io::Result<W> {
        let end = self.written.saturating_add(1024);
        let total = end.div_ceil(RECORD_BYTES).saturating_mul(RECORD_BYTES);
        self.pad(usize::try_from(total.saturating_sub(self.written)).map_err(io::Error::other)?)?;
        self.sink.flush()?;
        Ok(self.sink)
    }
    /// New.
    #[inline]
    pub fn new(sink: W) -> Self {
        Self {
            seen: HashSet::new(),
            sink,
            written: 0,
        }
    }

    fn pad(&mut self, len: usize) -> io::Result<()> {
        io::copy(
            &mut io::repeat(0).take(u64::try_from(len).unwrap_or(u64::MAX)),
            &mut self.sink,
        )
        .map(|_| ())
    }
}

/// Zip writer.
pub struct ZipWriter {
    seen: HashSet<String>,
    writer: zip::ZipWriter<io::Cursor<Vec<u8>>>,
}

impl fmt::Debug for ZipWriter {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZipWriter")
            .field("seen", &self.seen)
            .finish_non_exhaustive()
    }
}

impl Default for ZipWriter {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl ZipWriter {
    /// Add dir.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_dir(&mut self, name: &str, mode: u32) -> io::Result<()> {
        check_new(&mut self.seen, name)?;
        self.writer
            .add_directory(name, zip_options(mode))
            .map_err(io::Error::other)
    }

    /// Add file.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn add_file(&mut self, name: &str, data: &[u8], mode: u32) -> io::Result<()> {
        check_new(&mut self.seen, name)?;
        self.writer
            .start_file(name, zip_options(mode))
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
        check_link(name, target)?;
        check_new(&mut self.seen, name)?;
        self.writer
            .add_symlink(name, target, zip_options(0o777))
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
            seen: HashSet::new(),
            writer: zip::ZipWriter::new(io::Cursor::new(Vec::new())),
        }
    }
}

/// Fits ustar.
#[must_use]
#[inline]
pub fn fits_ustar(name: &str) -> bool {
    name.len() <= 100
        || name.match_indices('/').any(|(at, _)| {
            at <= 155
                && at.saturating_add(1) < name.len()
                && name.len().saturating_sub(at).saturating_sub(1) <= 100
        })
}

/// Gzip.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn gzip(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = flate2::GzBuilder::new()
        .mtime(0)
        .operating_system(255)
        .write(Vec::new(), flate2::Compression::best());
    encoder.write_all(data)?;
    encoder.finish()
}

fn check_new(seen: &mut HashSet<String>, name: &str) -> io::Result<()> {
    if let Some(reason) = member_name_error(name) {
        return Err(invalid_input(reason));
    }
    if !seen.insert(name.to_owned()) {
        return Err(invalid_input(format!(
            "archive member {name:?} is added twice"
        )));
    }
    Ok(())
}

fn check_link(name: &str, target: &str) -> io::Result<()> {
    link_target_error(name, target).map_or(Ok(()), |reason| Err(invalid_input(reason)))
}

fn ustar_header(
    seen: &mut HashSet<String>,
    name: &str,
    path: &str,
    kind: tar::EntryType,
    size: u64,
    mode: u32,
) -> io::Result<tar::Header> {
    check_new(seen, name)?;
    if size > MAX_USTAR_SIZE {
        return Err(invalid_input(format!(
            "tar member {name:?} is {size} bytes; a ustar header holds at most {MAX_USTAR_SIZE}"
        )));
    }
    if !fits_ustar(path) {
        return Err(invalid_input(format!(
            "tar member name {name:?} must be at most 100 bytes, or split at a '/' into a prefix of at most 155 bytes and a name of at most 100 bytes"
        )));
    }
    let mut header = tar::Header::new_ustar();
    header.set_entry_type(kind);
    header.set_mode(mode & 0o7777);
    header.set_uid(0);
    header.set_gid(0);
    header.set_size(size);
    header.set_mtime(0);
    header.set_path(path)?;
    Ok(header)
}

fn set_cksum(header: &mut tar::Header) -> io::Result<()> {
    header.set_cksum();
    let field = format!("{:06o}\0 ", header.cksum()?);
    header.as_old_mut().cksum.copy_from_slice(field.as_bytes());
    Ok(())
}

fn zip_options(mode: u32) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(9))
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(mode & 0o7777)
        .system(zip::System::Unix)
        .large_file(false)
}
