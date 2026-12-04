//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
mod write;

#[cfg(test)]
mod tests;

use core::fmt::Display;
use flate2::read::GzDecoder;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::fs::Permissions;
use std::io::{self, Read, Seek, Write as _};
use std::path::Path;
pub use write::{TarStream, TarWriter, ZipWriter, fits_ustar, gzip};
use zip::result::ZipError;

const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const ZIP_EMPTY_MAGIC: &[u8] = b"PK\x05\x06";

const MAX_LINK_HOPS: usize = 40;

#[cfg(windows)]
const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

const MAX_LINK_TARGET: u64 = 4096;

/// Format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Tar.
    Tar,
    /// Tar gz.
    TarGz,
    /// Zip.
    Zip,
}

impl Format {
    /// From name.
    #[must_use]
    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if name.ends_with(".tar.gz") {
            Some(Self::TarGz)
        } else if name.ends_with(".tar") {
            Some(Self::Tar)
        } else if name.ends_with(".zip") {
            Some(Self::Zip)
        } else {
            None
        }
    }

    fn magic_matches(self, head: &[u8]) -> bool {
        match self {
            Self::Tar => true,
            Self::TarGz => head.starts_with(GZIP_MAGIC),
            Self::Zip => head.starts_with(ZIP_MAGIC) || head.starts_with(ZIP_EMPTY_MAGIC),
        }
    }

    /// Suffix.
    #[must_use]
    #[inline]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Tar => ".tar",
            Self::TarGz => ".tar.gz",
            Self::Zip => ".zip",
        }
    }
}

/// Limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Max entries.
    pub max_entries: usize,
    /// Max entry bytes.
    pub max_entry_bytes: u64,
    /// Max total bytes.
    pub max_total_bytes: u64,
}

impl Default for Limits {
    #[inline]
    fn default() -> Self {
        Self {
            max_entries: 4096,
            max_entry_bytes: 512 << 20,
            max_total_bytes: 1 << 30,
        }
    }
}

/// Member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Executable.
    pub executable: bool,
    /// Name.
    pub name: String,
    /// Size.
    pub size: u64,
}

enum Kind {
    Dir,
    File { mode: Option<u32> },
    Other,
    Symlink { target: String },
}

struct Link {
    name: String,
    target: String,
}

struct Extraction<'a> {
    dest: &'a Path,
    entries: usize,
    keep: &'a dyn Fn(&str) -> bool,
    limits: Limits,
    links: HashMap<String, usize>,
    members: Vec<Member>,
    pending: Vec<Link>,
    seen: HashSet<String>,
    total: u64,
}

impl<'a> Extraction<'a> {
    fn add(&mut self, name: String, kind: Kind, body: &mut dyn Read) -> io::Result<()> {
        if !(self.keep)(&name) {
            return Ok(());
        }
        if self.entries >= self.limits.max_entries {
            return Err(invalid(format!(
                "archive has more than {} entries",
                self.limits.max_entries
            )));
        }
        self.entries += 1;
        let name = match (&kind, name.strip_suffix('/')) {
            (Kind::Dir, Some(dir)) => dir.to_owned(),
            _ => name,
        };
        if let Some(reason) = member_name_error(&name) {
            return Err(invalid(reason));
        }
        let key = name.to_lowercase();
        if self.below_link(&key) {
            return Err(invalid(format!(
                "archive member {name:?} lies below an archive symlink"
            )));
        }
        if !self.seen.insert(key.clone()) {
            return Err(invalid(format!("archive has duplicate member {name:?}")));
        }
        let path = self.dest.join(&name);
        match kind {
            Kind::File { mode } => self.write_file(name, &path, mode, body),
            Kind::Dir => fs::create_dir_all(&path).map_err(context(format!("create {name:?}"))),
            Kind::Symlink { target } => {
                if let Some(reason) = link_target_error(&name, &target) {
                    return Err(invalid(reason));
                }
                self.links.insert(key, self.pending.len());
                self.pending.push(Link { name, target });
                Ok(())
            }
            Kind::Other => Err(invalid(format!(
                "archive member {name:?} is not a regular file, directory or symlink"
            ))),
        }
    }

    fn below_link(&self, key: &str) -> bool {
        key.match_indices('/').any(|(at, _)| {
            key.get(..at)
                .is_some_and(|parent| self.links.contains_key(parent))
        })
    }

    fn create_links(&self) -> io::Result<()> {
        for link in &self.pending {
            let what = format!("create {:?}", link.name);
            let path = self.dest.join(&link.name);
            create_parent(&path).map_err(context(&what))?;
            let dir = self
                .resolve(&link.name, &link.target)
                .is_some_and(|member| self.dest.join(member).is_dir());
            symlink(&link.target, &path, dir).map_err(context(&what))?;
        }
        Ok(())
    }

    fn follow<'s>(
        &'s self,
        parts: &mut Vec<&'s str>,
        target: &'s str,
        hops: &mut usize,
    ) -> Option<()> {
        for segment in target.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                _ => {
                    parts.push(segment);
                    let key = parts.join("/").to_lowercase();
                    if let Some(link) = self.links.get(&key).and_then(|&at| self.pending.get(at)) {
                        *hops += 1;
                        if *hops > MAX_LINK_HOPS {
                            return None;
                        }
                        parts.pop();
                        self.follow(parts, &link.target, hops)?;
                    }
                }
            }
        }
        Some(())
    }
    fn new(dest: &'a Path, keep: &'a dyn Fn(&str) -> bool, limits: Limits) -> Self {
        Extraction {
            dest,
            keep,
            limits,
            entries: 0,
            seen: HashSet::new(),
            links: HashMap::new(),
            pending: Vec::new(),
            total: 0,
            members: Vec::new(),
        }
    }

    fn resolve(&self, name: &str, target: &str) -> Option<String> {
        let mut parts: Vec<&str> = name.split('/').collect();
        parts.pop();
        let mut hops = 0;
        self.follow(&mut parts, target, &mut hops)?;
        Some(parts.join("/"))
    }

    fn write_file(
        &mut self,
        name: String,
        path: &Path,
        mode: Option<u32>,
        body: &mut dyn Read,
    ) -> io::Result<()> {
        let what = format!("write {name:?}");
        create_parent(path).map_err(context(&what))?;
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(context(&what))?;
        let cap = self
            .limits
            .max_entry_bytes
            .min(self.limits.max_total_bytes.saturating_sub(self.total));
        let written =
            io::copy(&mut body.take(cap.saturating_add(1)), &mut out).map_err(context(&what))?;
        if written > cap {
            return Err(invalid(format!(
                "archive member {name:?} exceeds the extraction size cap"
            )));
        }
        out.flush().map_err(context(&what))?;
        self.total += written;
        let executable = mode.is_some_and(|mode| mode & 0o111 != 0);
        set_mode(&out, executable).map_err(context(&what))?;
        self.members.push(Member {
            name,
            size: written,
            executable,
        });
        Ok(())
    }
}

/// Entry kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// Dir.
    Dir,
    /// File.
    File,
    /// Hard link.
    HardLink,
    /// Other.
    Other,
    /// Symlink.
    Symlink,
}

/// Entry.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    /// Kind.
    pub kind: EntryKind,
    /// Link target.
    pub link_target: Option<&'a str>,
    /// Mode.
    pub mode: Option<u32>,
    /// Name.
    pub name: &'a str,
}

struct Visit<F> {
    entries: usize,
    f: F,
    limits: Limits,
    total: u64,
}

impl<F: FnMut(&Entry, &mut dyn Read) -> io::Result<()>> Visit<F> {
    fn entry(
        &mut self,
        name: String,
        kind: EntryKind,
        mode: Option<u32>,
        link_target: Option<&str>,
        body: &mut dyn Read,
    ) -> io::Result<()> {
        if self.entries >= self.limits.max_entries {
            return Err(invalid(format!(
                "archive has more than {} entries",
                self.limits.max_entries
            )));
        }
        self.entries += 1;
        let name = name.strip_prefix("./").unwrap_or(&name);
        let name = match (kind, name.strip_suffix('/')) {
            (EntryKind::Dir, Some(dir)) => dir,
            _ => name,
        };
        if kind == EntryKind::Dir && (name.is_empty() || name == ".") {
            return Ok(());
        }
        let name = name.to_owned();
        if let Some(reason) = member_name_error(&name) {
            return Err(invalid(reason));
        }
        let mut capped = Capped {
            inner: body,
            left: self
                .limits
                .max_entry_bytes
                .min(self.limits.max_total_bytes.saturating_sub(self.total)),
            read: 0,
            name: &name,
        };
        let entry = Entry {
            name: &name,
            kind,
            mode,
            link_target,
        };
        (self.f)(&entry, &mut capped)?;
        self.total += capped.read;
        Ok(())
    }
}

struct Capped<'a> {
    inner: &'a mut dyn Read,
    left: u64,
    name: &'a str,
    read: u64,
}

impl Read for Capped<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = usize::try_from(self.left.saturating_add(1))
            .unwrap_or(usize::MAX)
            .min(buf.len());
        let n = self.inner.read(buf.get_mut(..want).unwrap_or_default())?;
        let n64 = n as u64;
        if n64 > self.left {
            return Err(invalid(format!(
                "archive member {:?} exceeds the read size cap",
                self.name
            )));
        }
        self.left -= n64;
        self.read += n64;
        Ok(n)
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn context(what: impl Display) -> impl FnOnce(io::Error) -> io::Error {
    move |e| io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// Member name error.
#[must_use]
#[inline]
pub fn member_name_error(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("archive member name must not be empty".to_owned());
    }
    if name.contains('\0') {
        return Some(format!("archive member name {name:?} contains NUL"));
    }
    if name.starts_with('/') {
        return Some(format!("archive member name {name:?} must be relative"));
    }
    if name.contains('\\') {
        return Some(format!(
            "archive member name {name:?} must use '/' separators"
        ));
    }
    if name.contains(':') {
        return Some(format!("archive member name {name:?} must not contain ':'"));
    }
    for segment in name.split('/') {
        if segment.is_empty() {
            return Some(format!(
                "archive member name {name:?} must not contain empty segments"
            ));
        }
        if segment == "." || segment == ".." {
            return Some(format!(
                "archive member name {name:?} must not contain '.' or '..'"
            ));
        }
        if segment.ends_with(['.', ' ']) {
            return Some(format!(
                "archive member name {name:?} must not end a segment with '.' or ' '"
            ));
        }
        if is_device_name(segment) {
            return Some(format!(
                "archive member name {name:?} uses a Windows device name"
            ));
        }
    }
    None
}

/// Link target error.
#[must_use]
#[inline]
pub fn link_target_error(name: &str, target: &str) -> Option<String> {
    let outside = || {
        Some(format!(
            "archive symlink {name:?} -> {target:?} points outside the extraction target"
        ))
    };
    if target.is_empty() || target.starts_with('/') || target.contains(['\\', ':', '\0']) {
        return outside();
    }
    let mut depth = name.matches('/').count();
    let mut descended = false;
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." if descended => return outside(),
            ".." => match depth.checked_sub(1) {
                Some(up) => depth = up,
                None => return outside(),
            },
            _ => descended = true,
        }
    }
    None
}

fn is_device_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let numbered = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || matches!(numbered, Some(n) if n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn create_parent(path: &Path) -> io::Result<()> {
    path.parent()
        .map_or(Ok(()), |parent| fs::create_dir_all(parent))
}

#[cfg(unix)]
fn symlink(target: &str, path: &Path, _dir: bool) -> io::Result<()> {
    std::os::unix::fs::symlink(target, path)
}

#[cfg(windows)]
fn symlink(target: &str, path: &Path, dir: bool) -> io::Result<()> {
    let target = target.replace('/', "\\");
    let made = if dir {
        std::os::windows::fs::symlink_dir(&target, path)
    } else {
        std::os::windows::fs::symlink_file(&target, path)
    };
    made.map_err(|e| {
        if e.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD) {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Windows may not create symlinks for this user; turn on Developer Mode (Settings > System > For developers)",
            )
        } else {
            e
        }
    })
}

#[cfg(not(any(unix, windows)))]
fn symlink(_target: &str, path: &Path, _dir: bool) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "cannot extract the archive symlink {} on this platform",
            path.display()
        ),
    ))
}

#[cfg(unix)]
fn set_mode(file: &File, executable: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if executable { 0o755 } else { 0o644 };
    file.set_permissions(Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_file: &File, _executable: bool) -> io::Result<()> {
    Ok(())
}

fn prepare_dest(dest: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dest) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir_all(dest),
        Err(e) => Err(e),
        Ok(meta) if !meta.file_type().is_dir() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("extraction target {} is not a directory", dest.display()),
        )),
        Ok(_) => {
            if fs::read_dir(dest)?.next().is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("extraction target {} is not empty", dest.display()),
                ));
            }
            Ok(())
        }
    }
}

/// Extract.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn extract(
    archive: &Path,
    format: Format,
    dest: &Path,
    limits: Limits,
) -> io::Result<Vec<Member>> {
    extract_matching(archive, format, dest, limits, |_| true)
}

/// Extract matching.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn extract_matching(
    archive: &Path,
    format: Format,
    dest: &Path,
    limits: Limits,
    keep: impl Fn(&str) -> bool,
) -> io::Result<Vec<Member>> {
    let file = File::open(archive).map_err(context(archive.display()))?;
    unpack(
        file,
        &archive.display().to_string(),
        format,
        dest,
        limits,
        &keep,
    )
}

/// Extract bytes.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn extract_bytes(
    bytes: &[u8],
    format: Format,
    dest: &Path,
    limits: Limits,
) -> io::Result<Vec<Member>> {
    unpack(
        io::Cursor::new(bytes),
        "the archive",
        format,
        dest,
        limits,
        &|_| true,
    )
}

fn unpack(
    mut source: impl Read + Seek,
    label: &str,
    format: Format,
    dest: &Path,
    limits: Limits,
    keep: &dyn Fn(&str) -> bool,
) -> io::Result<Vec<Member>> {
    check_magic(&mut source, label, format)?;
    prepare_dest(dest)?;
    let mut run = Extraction::new(dest, keep, limits);
    match format {
        Format::Tar => extract_tar(source, &mut run)?,
        Format::TarGz => {
            let mut gz = GzDecoder::new(source);
            extract_tar(&mut gz, &mut run)?;
            io::copy(
                &mut gz.by_ref().take(limits.max_total_bytes),
                &mut io::sink(),
            )?;
        }
        Format::Zip => extract_zip(source, &mut run)?,
    }
    run.create_links()?;
    Ok(run.members)
}

fn check_magic(source: &mut (impl Read + Seek), label: &str, format: Format) -> io::Result<()> {
    let mut head = [0u8; 4];
    let read = read_head(source, &mut head)?;
    if !format.magic_matches(head.get(..read).unwrap_or_default()) {
        return Err(invalid(format!(
            "{label} does not look like a {} archive",
            format.suffix()
        )));
    }
    source.rewind()?;
    Ok(())
}

/// Visit.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn visit(
    source: impl Read + Seek,
    format: Format,
    limits: Limits,
    mut f: impl FnMut(&str, EntryKind, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    visit_entries(source, format, limits, |entry, body| {
        f(entry.name, entry.kind, body)
    })
}

/// Visit entries.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn visit_entries(
    mut source: impl Read + Seek,
    format: Format,
    limits: Limits,
    f: impl FnMut(&Entry, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    check_magic(&mut source, "the archive", format)?;
    let mut run = Visit {
        limits,
        entries: 0,
        total: 0,
        f,
    };
    match format {
        Format::Tar => walk_tar(source, &mut run),
        Format::TarGz => {
            let mut gz = GzDecoder::new(source);
            walk_tar(&mut gz, &mut run)?;
            io::copy(
                &mut gz.by_ref().take(limits.max_total_bytes),
                &mut io::sink(),
            )?;
            Ok(())
        }
        Format::Zip => walk_zip(source, &mut run),
    }
}

/// Visit tar.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn visit_tar(
    source: impl Read,
    limits: Limits,
    mut f: impl FnMut(&str, EntryKind, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    visit_tar_entries(source, limits, |entry, body| {
        f(entry.name, entry.kind, body)
    })
}

/// Visit tar entries.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn visit_tar_entries(
    source: impl Read,
    limits: Limits,
    f: impl FnMut(&Entry, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    let mut run = Visit {
        limits,
        entries: 0,
        total: 0,
        f,
    };
    walk_tar(source, &mut run)
}

/// Gunzip.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn gunzip(source: impl Read, max_bytes: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    GzDecoder::new(source)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(invalid(format!("gzip stream exceeds {max_bytes} bytes")));
    }
    Ok(bytes)
}

fn walk_tar<F>(source: impl Read, run: &mut Visit<F>) -> io::Result<()>
where
    F: FnMut(&Entry, &mut dyn Read) -> io::Result<()>,
{
    let mut tar = tar::Archive::new(source);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_pax_global_extensions() {
            continue;
        }
        let name = utf8(entry.path_bytes().into_owned(), "member name")?;
        let kind = if entry_type.is_file() {
            EntryKind::File
        } else if entry_type.is_dir() {
            EntryKind::Dir
        } else if entry_type.is_symlink() {
            EntryKind::Symlink
        } else if entry_type.is_hard_link() {
            EntryKind::HardLink
        } else {
            EntryKind::Other
        };
        let mode = entry.header().mode().ok().map(|mode| mode & 0o7777);
        let link_target = match kind {
            EntryKind::Symlink | EntryKind::HardLink => Some(utf8(
                entry.link_name_bytes().unwrap_or_default().into_owned(),
                "link target",
            )?),
            EntryKind::File | EntryKind::Dir | EntryKind::Other => None,
        };
        run.entry(name, kind, mode, link_target.as_deref(), &mut entry)?;
    }
    Ok(())
}

fn walk_zip<F>(source: impl Read + Seek, run: &mut Visit<F>) -> io::Result<()>
where
    F: FnMut(&Entry, &mut dyn Read) -> io::Result<()>,
{
    let mut zip = zip::ZipArchive::new(source).map_err(|e| invalid(format!("zip: {e}")))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|e| invalid(format!("zip: {e}")))?;
        let name = entry
            .name()
            .map_err(|e| invalid(format!("zip: {e}")))?
            .into_owned();
        let kind = if entry.is_symlink() {
            EntryKind::Symlink
        } else if entry.is_dir() {
            EntryKind::Dir
        } else if entry.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };
        let mode = entry
            .unix_mode()
            .filter(|_| entry.system() == zip::System::Unix)
            .map(|mode| mode & 0o7777);
        run.entry(name, kind, mode, None, &mut entry)?;
    }
    Ok(())
}

/// Read zip member.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn read_zip_member(archive: &Path, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let file = File::open(archive).map_err(context(archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| invalid(format!("zip: {e}")))?;
    let entry = match zip.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(invalid(format!("zip: {e}"))),
    };
    let mut bytes = Vec::new();
    entry
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(invalid(format!(
            "archive member {name:?} exceeds {max_bytes} bytes"
        )));
    }
    Ok(Some(bytes))
}

/// Zip names.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn zip_names(source: impl Read + Seek) -> io::Result<Vec<String>> {
    let mut zip = zip::ZipArchive::new(source).map_err(|e| invalid(format!("zip: {e}")))?;
    (0..zip.len())
        .map(|index| {
            let entry = zip
                .by_index_raw(index)
                .map_err(|e| invalid(format!("zip: {e}")))?;
            let name = entry.name().map_err(|e| invalid(format!("zip: {e}")))?;
            Ok(name.into_owned())
        })
        .collect()
}

/// Check zip.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check_zip(source: impl Read + Seek, limits: Limits) -> io::Result<()> {
    visit(source, Format::Zip, limits, |_, _, body| {
        io::copy(body, &mut io::sink()).map(drop)
    })
}

fn read_head(file: &mut impl Read, head: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while let Some(rest) = head.get_mut(filled..).filter(|rest| !rest.is_empty()) {
        let n = file.read(rest)?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

fn utf8(bytes: Vec<u8>, what: &str) -> io::Result<String> {
    String::from_utf8(bytes)
        .map_err(|e| invalid(format!("archive {what} is not UTF-8: {}", e.utf8_error())))
}

fn extract_tar(source: impl Read, run: &mut Extraction<'_>) -> io::Result<()> {
    let mut tar = tar::Archive::new(source);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let entry_type = entry.header().entry_type();
        if entry_type.is_pax_global_extensions() {
            continue;
        }
        let name = utf8(entry.path_bytes().into_owned(), "member name")?;
        let kind = if entry_type.is_file() {
            Kind::File {
                mode: Some(entry.header().mode()?),
            }
        } else if entry_type.is_dir() {
            Kind::Dir
        } else if entry_type.is_symlink() {
            let target = entry
                .link_name_bytes()
                .map(|bytes| bytes.into_owned())
                .unwrap_or_default();
            Kind::Symlink {
                target: utf8(target, "symlink target")?,
            }
        } else {
            Kind::Other
        };
        run.add(name, kind, &mut entry)?;
    }
    Ok(())
}

fn extract_zip(source: impl Read + Seek, run: &mut Extraction<'_>) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(source).map_err(|e| invalid(format!("zip: {e}")))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|e| invalid(format!("zip: {e}")))?;
        let name = entry
            .name()
            .map_err(|e| invalid(format!("zip: {e}")))?
            .into_owned();
        let kind = if entry.is_symlink() {
            let mut target = Vec::new();
            (&mut entry)
                .take(MAX_LINK_TARGET + 1)
                .read_to_end(&mut target)?;
            if target.len() as u64 > MAX_LINK_TARGET {
                return Err(invalid(format!(
                    "archive symlink {name:?} has a target over {MAX_LINK_TARGET} bytes"
                )));
            }
            Kind::Symlink {
                target: utf8(target, "symlink target")?,
            }
        } else if entry.is_dir() {
            Kind::Dir
        } else if entry.is_file() {
            Kind::File {
                mode: entry
                    .unix_mode()
                    .filter(|_| entry.system() == zip::System::Unix),
            }
        } else {
            Kind::Other
        };
        run.add(name, kind, &mut entry)?;
    }
    Ok(())
}
