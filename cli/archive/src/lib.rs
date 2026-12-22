#[cfg(test)]
mod tests;
mod write;

use core::fmt::Display;
use dx_os_sys_core::fs::{link_dir, link_file, set_file_executable};
use flate2::read::GzDecoder;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::io::{self, Read, Seek, Write as _};
use std::path::{MAIN_SEPARATOR_STR, Path};
pub use write::{TarStream, TarWriter, ZipWriter, fits_ustar, gzip, gzip_writer};
use zip::result::ZipError;

const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const ZIP_EMPTY_MAGIC: &[u8] = b"PK\x05\x06";

const MAX_LINK_HOPS: usize = 40;

const MAX_LINK_TARGET: u64 = 4096;

const TAR_ENTRY_OVERHEAD: u64 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Tar,
    TarGz,
    Zip,
}

impl Format {
    #[must_use]
    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        let lowered = name.to_ascii_lowercase();
        if lowered.strip_suffix(".tar.gz").is_some() {
            Some(Self::TarGz)
        } else if lowered.strip_suffix(".tar").is_some() {
            Some(Self::Tar)
        } else if lowered.strip_suffix(".zip").is_some() {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_entries: usize,
    pub max_entry_bytes: u64,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub executable: bool,
    pub name: String,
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

struct Extraction<'ext> {
    dest: &'ext Path,
    entries: usize,
    keep: &'ext dyn Fn(&str) -> bool,
    limits: Limits,
    links: HashMap<String, usize>,
    members: Vec<Member>,
    pending: Vec<Link>,
    seen: HashSet<String>,
    total: u64,
    windows: bool,
}

impl<'ext> Extraction<'ext> {
    fn add(&mut self, raw_name: String, kind: Kind, body: &mut dyn Read) -> io::Result<()> {
        if !(self.keep)(&raw_name) {
            return Ok(());
        }
        if self.entries >= self.limits.max_entries {
            return Err(invalid(format!(
                "archive has more than {} entries",
                self.limits.max_entries
            )));
        }
        self.entries = self.entries.saturating_add(1);
        let name = match (&kind, raw_name.strip_suffix('/')) {
            (&Kind::Dir, Some(dir)) => dir.to_owned(),
            _ => raw_name,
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
                let _previous = self.links.insert(key, self.pending.len());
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
            let source = self
                .resolve(&link.name, &link.target)
                .map(|member| self.dest.join(member))
                .filter(|source| source.exists());
            let dir = source.as_deref().is_some_and(Path::is_dir);
            make_link(
                link_kind(self.windows, dir),
                &link.target,
                source.as_deref(),
                &path,
            )
            .map_err(context(&what))?;
        }
        Ok(())
    }

    fn follow<'link>(
        &'link self,
        parts: &mut Vec<&'link str>,
        target: &'link str,
        hops: &mut usize,
    ) -> Option<()> {
        for segment in target.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    let _parent = parts.pop()?;
                }
                _ => {
                    parts.push(segment);
                    let key = parts.join("/").to_lowercase();
                    if let Some(link) = self.links.get(&key).and_then(|&at| self.pending.get(at)) {
                        *hops = hops.saturating_add(1);
                        if *hops > MAX_LINK_HOPS {
                            return None;
                        }
                        let _parent = parts.pop();
                        self.follow(parts, &link.target, hops)?;
                    }
                }
            }
        }
        Some(())
    }
    fn new(dest: &'ext Path, keep: &'ext dyn Fn(&str) -> bool, limits: Limits) -> Self {
        Extraction {
            dest,
            entries: 0,
            keep,
            limits,
            links: HashMap::new(),
            members: Vec::new(),
            pending: Vec::new(),
            seen: HashSet::new(),
            total: 0,
            windows: cfg!(windows),
        }
    }

    fn resolve(&self, name: &str, target: &str) -> Option<String> {
        let mut parts: Vec<&str> = name.split('/').collect();
        let _parent = parts.pop();
        let mut hops = 0usize;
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
        self.total = self.total.saturating_add(written);
        let executable = mode.is_some_and(|bits| bits & 0o111 != 0);
        set_file_executable(&out, executable).map_err(context(&what))?;
        self.members.push(Member {
            executable,
            name,
            size: written,
        });
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Dir,
    File,
    HardLink,
    Other,
    Symlink,
}

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'entry> {
    pub kind: EntryKind,
    pub link_target: Option<&'entry str>,
    pub mode: Option<u32>,
    pub name: &'entry str,
}

struct Visit<F> {
    callback: F,
    entries: usize,
    limits: Limits,
    total: u64,
}

impl<F: FnMut(&Entry<'_>, &mut dyn Read) -> io::Result<()>> Visit<F> {
    fn entry(
        &mut self,
        raw_name: &str,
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
        self.entries = self.entries.saturating_add(1);
        let unprefixed = raw_name.strip_prefix("./").unwrap_or(raw_name);
        let trimmed = match (kind, unprefixed.strip_suffix('/')) {
            (EntryKind::Dir, Some(dir)) => dir,
            _ => unprefixed,
        };
        if kind == EntryKind::Dir && (trimmed.is_empty() || trimmed == ".") {
            return Ok(());
        }
        let name = trimmed.to_owned();
        if let Some(reason) = member_name_error(&name) {
            return Err(invalid(reason));
        }
        let mut capped = Capped {
            inner: body,
            left: self
                .limits
                .max_entry_bytes
                .min(self.limits.max_total_bytes.saturating_sub(self.total)),
            over: || format!("archive member {name:?} exceeds the read size cap"),
            read: 0,
        };
        let entry = Entry {
            kind,
            link_target,
            mode,
            name: &name,
        };
        (self.callback)(&entry, &mut capped)?;
        self.total = self.total.saturating_add(capped.read);
        Ok(())
    }
}

struct Capped<Source, Over> {
    inner: Source,
    left: u64,
    over: Over,
    read: u64,
}

impl<Source: Read, Over: Fn() -> String> Read for Capped<Source, Over> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let want = usize::try_from(self.left.saturating_add(1))
            .unwrap_or(usize::MAX)
            .min(buf.len());
        let count = self.inner.read(buf.get_mut(..want).unwrap_or_default())?;
        let n64 = u64::try_from(count).unwrap_or(u64::MAX);
        if n64 > self.left {
            return Err(invalid((self.over)()));
        }
        self.left = self.left.saturating_sub(n64);
        self.read = self.read.saturating_add(n64);
        Ok(count)
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn invalid_input(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn context(what: impl Display) -> impl FnOnce(io::Error) -> io::Error {
    move |error| io::Error::new(error.kind(), format!("{what}: {error}"))
}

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
    ) || matches!(numbered, Some(digits) if digits.len() == 1 && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

fn create_parent(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), fs::create_dir_all)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkKind {
    Symlink { dir: bool },
    Junction,
    Copy,
}

fn link_kind(windows: bool, dir: bool) -> LinkKind {
    match (windows, dir) {
        (false, dir) => LinkKind::Symlink { dir },
        (true, true) => LinkKind::Junction,
        (true, false) => LinkKind::Copy,
    }
}

fn make_link(kind: LinkKind, target: &str, source: Option<&Path>, path: &Path) -> io::Result<()> {
    match (kind, source) {
        (LinkKind::Symlink { dir }, _) => {
            let native = target.replace('/', MAIN_SEPARATOR_STR);
            let make = if dir { link_dir } else { link_file };
            make(Path::new(&native), path)
        }
        (LinkKind::Junction, Some(source)) => link_dir(&std::path::absolute(source)?, path),
        (LinkKind::Copy, Some(source)) => {
            fs::hard_link(source, path).or_else(|_| fs::copy(source, path).map(drop))
        }
        (LinkKind::Junction | LinkKind::Copy, None) => Ok(()),
    }
}

fn prepare_dest(dest: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dest) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir_all(dest),
        Err(error) => Err(error),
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

#[inline]
pub fn extract(
    archive: &Path,
    format: Format,
    dest: &Path,
    limits: Limits,
) -> io::Result<Vec<Member>> {
    extract_matching(archive, format, dest, limits, |_| true)
}

#[inline]
pub fn extract_matching<Keep>(
    archive: &Path,
    format: Format,
    dest: &Path,
    limits: Limits,
    keep: Keep,
) -> io::Result<Vec<Member>>
where
    Keep: Fn(&str) -> bool,
{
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

#[inline]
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
        Format::TarGz => read_decoded_tar(GzDecoder::new(source), limits, |tar| {
            extract_tar(tar, &mut run)
        })?,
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

#[inline]
pub fn visit<Source, Callback>(
    source: Source,
    format: Format,
    limits: Limits,
    mut callback: Callback,
) -> io::Result<()>
where
    Source: Read + Seek,
    Callback: FnMut(&str, EntryKind, &mut dyn Read) -> io::Result<()>,
{
    visit_entries(source, format, limits, |entry, body| {
        callback(entry.name, entry.kind, body)
    })
}

#[inline]
pub fn visit_entries<Source, Callback>(
    mut source: Source,
    format: Format,
    limits: Limits,
    callback: Callback,
) -> io::Result<()>
where
    Source: Read + Seek,
    Callback: FnMut(&Entry<'_>, &mut dyn Read) -> io::Result<()>,
{
    check_magic(&mut source, "the archive", format)?;
    let mut run = Visit {
        callback,
        entries: 0,
        limits,
        total: 0,
    };
    match format {
        Format::Tar => walk_tar(source, &mut run),
        Format::TarGz => read_decoded_tar(GzDecoder::new(source), limits, |tar| {
            walk_tar(tar, &mut run)
        }),
        Format::Zip => walk_zip(source, &mut run),
    }
}

#[inline]
pub fn visit_tar<Source, Callback>(
    source: Source,
    limits: Limits,
    mut callback: Callback,
) -> io::Result<()>
where
    Source: Read,
    Callback: FnMut(&str, EntryKind, &mut dyn Read) -> io::Result<()>,
{
    visit_tar_entries(source, limits, |entry, body| {
        callback(entry.name, entry.kind, body)
    })
}

#[inline]
pub fn visit_decoded_tar<Decoder, Callback>(
    decoder: Decoder,
    limits: Limits,
    callback: Callback,
) -> io::Result<()>
where
    Decoder: Read,
    Callback: FnMut(&str, EntryKind, &mut dyn Read) -> io::Result<()>,
{
    read_decoded_tar(decoder, limits, |tar| visit_tar(tar, limits, callback))
}

fn read_decoded_tar(
    decoder: impl Read,
    limits: Limits,
    read: impl FnOnce(&mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    let limit = u64::try_from(limits.max_entries)
        .unwrap_or(u64::MAX)
        .saturating_mul(TAR_ENTRY_OVERHEAD)
        .saturating_add(limits.max_total_bytes);
    let mut tar = Capped {
        inner: decoder,
        left: limit,
        over: || format!("archive unpacks to more than {limit} bytes"),
        read: 0,
    };
    read(&mut tar)?;
    io::copy(&mut tar, &mut io::sink()).map(drop)
}

#[inline]
pub fn visit_tar_entries<Source, Callback>(
    source: Source,
    limits: Limits,
    callback: Callback,
) -> io::Result<()>
where
    Source: Read,
    Callback: FnMut(&Entry<'_>, &mut dyn Read) -> io::Result<()>,
{
    let mut run = Visit {
        callback,
        entries: 0,
        limits,
        total: 0,
    };
    walk_tar(source, &mut run)
}

#[inline]
pub fn gunzip<Source>(source: Source, max_bytes: u64) -> io::Result<Vec<u8>>
where
    Source: Read,
{
    let mut bytes = Vec::new();
    let _read = GzDecoder::new(source)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(invalid(format!("gzip stream exceeds {max_bytes} bytes")));
    }
    Ok(bytes)
}

fn walk_tar<F>(source: impl Read, run: &mut Visit<F>) -> io::Result<()>
where
    F: FnMut(&Entry<'_>, &mut dyn Read) -> io::Result<()>,
{
    let mut tar = tar::Archive::new(source);
    for item in tar.entries()? {
        let mut entry = item?;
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
        run.entry(&name, kind, mode, link_target.as_deref(), &mut entry)?;
    }
    Ok(())
}

fn walk_zip<F>(source: impl Read + Seek, run: &mut Visit<F>) -> io::Result<()>
where
    F: FnMut(&Entry<'_>, &mut dyn Read) -> io::Result<()>,
{
    let mut zip = zip::ZipArchive::new(source).map_err(|error| invalid(format!("zip: {error}")))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| invalid(format!("zip: {error}")))?;
        let name = entry
            .name()
            .map_err(|error| invalid(format!("zip: {error}")))?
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
        run.entry(&name, kind, mode, None, &mut entry)?;
    }
    Ok(())
}

#[inline]
pub fn read_zip_member(archive: &Path, name: &str, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let file = File::open(archive).map_err(context(archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| invalid(format!("zip: {error}")))?;
    let entry = match zip.by_name(name) {
        Ok(entry) => entry,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(invalid(format!("zip: {error}"))),
    };
    let mut bytes = Vec::new();
    let _read = entry
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(invalid(format!(
            "archive member {name:?} exceeds {max_bytes} bytes"
        )));
    }
    Ok(Some(bytes))
}

#[must_use]
#[inline]
pub fn top_dir<'name, Names>(names: Names) -> Option<&'name str>
where
    Names: IntoIterator<Item = &'name String>,
{
    let mut tops = names
        .into_iter()
        .map(|name| name.split_once('/').map(|(top, _)| top));
    let first = tops.next()??;
    tops.all(|top| top == Some(first)).then_some(first)
}

#[inline]
pub fn zip_names<Source>(source: Source) -> io::Result<Vec<String>>
where
    Source: Read + Seek,
{
    let mut zip = zip::ZipArchive::new(source).map_err(|error| invalid(format!("zip: {error}")))?;
    (0..zip.len())
        .map(|index| {
            let entry = zip
                .by_index_raw(index)
                .map_err(|error| invalid(format!("zip: {error}")))?;
            let name = entry
                .name()
                .map_err(|error| invalid(format!("zip: {error}")))?;
            Ok(name.into_owned())
        })
        .collect()
}

#[inline]
pub fn check_zip<Source>(source: Source, limits: Limits) -> io::Result<()>
where
    Source: Read + Seek,
{
    visit(source, Format::Zip, limits, |_, _, body| {
        io::copy(body, &mut io::sink()).map(drop)
    })
}

fn read_head(file: &mut impl Read, head: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0usize;
    while let Some(rest) = head.get_mut(filled..).filter(|rest| !rest.is_empty()) {
        let count = file.read(rest)?;
        if count == 0 {
            break;
        }
        filled = filled.saturating_add(count);
    }
    Ok(filled)
}

fn utf8(bytes: Vec<u8>, what: &str) -> io::Result<String> {
    String::from_utf8(bytes).map_err(|error| {
        invalid(format!(
            "archive {what} is not UTF-8: {}",
            error.utf8_error()
        ))
    })
}

fn extract_tar(source: impl Read, run: &mut Extraction<'_>) -> io::Result<()> {
    let mut tar = tar::Archive::new(source);
    for item in tar.entries()? {
        let mut entry = item?;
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
            let target = entry.link_name_bytes().unwrap_or_default().into_owned();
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
    let mut zip = zip::ZipArchive::new(source).map_err(|error| invalid(format!("zip: {error}")))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| invalid(format!("zip: {error}")))?;
        let name = entry
            .name()
            .map_err(|error| invalid(format!("zip: {error}")))?
            .into_owned();
        let kind = if entry.is_symlink() {
            let mut target = Vec::new();
            let _read = (&mut entry)
                .take(MAX_LINK_TARGET + 1)
                .read_to_end(&mut target)?;
            if u64::try_from(target.len()).unwrap_or(u64::MAX) > MAX_LINK_TARGET {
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
