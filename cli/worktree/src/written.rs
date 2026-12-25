use std::collections::BTreeMap;
use std::fs::{self, File, Metadata, Permissions};
use std::io::{self, Read, Write as _};
use std::path::Path;

use dx_atomic_fs::StagedFile;
use dx_atomic_fs::path_io::{self, PathIoError};

use super::git;

const COPIES: &str = "dx-copies";

pub(crate) type Copies = BTreeMap<String, String>;

pub(crate) fn copies(checkout: &Path) -> Result<Copies, PathIoError> {
    let Some(admin) = git::admin_dir(checkout) else {
        return Ok(Copies::new());
    };
    Ok(path_io::read_to_string_if_exists(&admin.join(COPIES))?
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once("  "))
        .map(|(digest, name)| (name.to_owned(), digest.to_owned()))
        .collect())
}

pub(crate) fn drop_unreadable_copies(checkout: &Path) -> Result<(), PathIoError> {
    copies(checkout)
        .map(drop)
        .or_else(|unread| fs::remove_file(unread.path()).map_err(|_undeletable| unread))
}

struct Tee<'file> {
    source: File,
    target: &'file mut File,
}

impl Read for Tee<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.source.read(buf)?;
        self.target.write_all(buf.get(..read).unwrap_or_default())?;
        Ok(read)
    }
}

pub(crate) fn create(file: &Path, text: &str) -> io::Result<bool> {
    commit_text(StagedFile::create(file)?, text)
}

pub(crate) fn create_like(file: &Path, text: &str, source: &Metadata) -> io::Result<bool> {
    commit_text(StagedFile::create_with(file, &source.permissions())?, text)
}

fn commit_text(mut staged: StagedFile, text: &str) -> io::Result<bool> {
    staged.file_mut().write_all(text.as_bytes())?;
    staged.commit_new()
}

pub(crate) fn replace(file: &Path, before: &str, after: &str) -> io::Result<bool> {
    if !dx_atomic_fs::holds(file, before.as_bytes()) {
        return Ok(false);
    }
    if before != after {
        dx_atomic_fs::write_scratch(file, after.as_bytes())?;
    }
    Ok(true)
}

pub(crate) fn replace_private(
    file: &Path,
    before: &str,
    after: &str,
    source: &Metadata,
) -> io::Result<bool> {
    let Some(narrowed) = narrowed(&fs::metadata(file)?, source) else {
        return replace(file, before, after);
    };
    if !dx_atomic_fs::holds(file, before.as_bytes()) {
        return Ok(false);
    }
    let mut staged = StagedFile::create_with(file, &narrowed)?;
    staged.file_mut().write_all(after.as_bytes())?;
    staged.commit()?;
    Ok(true)
}

#[cfg(unix)]
fn narrowed(file: &Metadata, source: &Metadata) -> Option<Permissions> {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = file.permissions().mode() & 0o777;
    let shared = mode & source.permissions().mode();
    (shared != mode).then(|| Permissions::from_mode(shared))
}

#[cfg(not(unix))]
fn narrowed(_file: &Metadata, _source: &Metadata) -> Option<Permissions> {
    None
}

pub(crate) fn copy(from: &Path, to: &Path) -> io::Result<Option<String>> {
    let source = File::open(from)?;
    let permissions = source.metadata()?.permissions();
    let mut staged = StagedFile::create_with(to, &permissions)?;
    let target = staged.file_mut();
    target.set_permissions(permissions)?;
    let digest = dx_digest::sha256_reader_hex(Tee { source, target })?;
    Ok(staged.commit_new()?.then_some(digest))
}

pub(crate) fn remember(checkout: &Path, files: &[(&str, String)]) -> io::Result<()> {
    let Some(admin) = git::admin_dir(checkout).filter(|_| !files.is_empty()) else {
        return Ok(());
    };
    let mut known = copies(checkout)?;
    for (name, digest) in files {
        let _before = known.insert((*name).to_owned(), digest.clone());
    }
    let text: String = known
        .iter()
        .map(|(name, digest)| dx_digest::sha256sum_line(digest, name))
        .collect();
    dx_atomic_fs::write_scratch(&admin.join(COPIES), text.as_bytes())
}
