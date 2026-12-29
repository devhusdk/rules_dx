pub mod managed;

use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
#[cfg(unix)]
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

#[cfg(test)]
use dx_testing::CommandExt as _;
pub use managed::{
    EntryKind, LeafError, LinkPolicy, Mechanism, PointerKind, classify, create_pointer, link_leaf,
    materialize_file, materialize_file_with, remove_managed, replace_pointer,
};
#[cfg(test)]
use std::env;
use std::fs;
#[cfg(test)]
use std::process;
use std::thread;
#[cfg(test)]
use std::time;

const STAGING_SUFFIX: &str = ".tmp";
const STAGING_NAME_MAX: usize = 200;

const STALE_STAGING_AGE: Duration = Duration::from_hours(1);

const SYNC_WORKERS: usize = 32;

static SKIP_FLUSHES: AtomicBool = AtomicBool::new(false);

// Why: a flush only matters after a power loss, and tests spend most of their time in it.
#[inline]
pub fn skip_flushes() {
    SKIP_FLUSHES.store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub(crate) enum Durability {
    Synced,
    Unsynced,
}

#[derive(Debug)]
pub struct StagedFile {
    dest: PathBuf,
    staging: tempfile::NamedTempFile,
}

impl StagedFile {
    #[inline]
    pub fn commit(self) -> io::Result<()> {
        persist(self.staging, &self.dest, Durability::Synced)
    }

    #[inline]
    pub fn commit_as(self, dest: &Path) -> io::Result<()> {
        persist(self.staging, dest, Durability::Synced)
    }

    #[inline]
    pub fn commit_new(self) -> io::Result<bool> {
        let sealed = seal(self.staging, Durability::Unsynced)?;
        match sealed.persist_noclobber(long_path(&self.dest)?) {
            Ok(()) => Ok(true),
            Err(refused) if refused.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(refused) => Err(refused.error),
        }
    }

    #[inline]
    pub fn create(dest: &Path) -> io::Result<Self> {
        let staging = staging_for(dest)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            staging
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))?;
        }
        Ok(Self {
            dest: dest.to_owned(),
            staging,
        })
    }

    #[inline]
    pub fn create_with(dest: &Path, permissions: &fs::Permissions) -> io::Result<Self> {
        Ok(Self {
            dest: dest.to_owned(),
            staging: staging_with(dest, &|path| open_staging_with(path, permissions))?,
        })
    }

    #[inline]
    pub fn file_mut(&mut self) -> &mut File {
        self.staging.as_file_mut()
    }

    #[inline]
    #[must_use]
    pub fn path(&self) -> &Path {
        self.staging.path()
    }
}

fn staging_for(path: &Path) -> io::Result<tempfile::NamedTempFile> {
    staging_with(path, &open_private_staging)
}

fn staging_with(
    path: &Path,
    open: &dyn Fn(&Path) -> io::Result<File>,
) -> io::Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .filter(|candidate| !candidate.as_os_str().is_empty());
    if let Some(dir) = parent {
        create_dirs(dir)?;
    }
    tempfile::Builder::new()
        .prefix(&staging_prefix(path))
        .suffix(STAGING_SUFFIX)
        .make_in(long_path(parent.unwrap_or_else(|| Path::new(".")))?, open)
}

pub(crate) fn create_dirs(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(long_path(dir)?).map_err(|error| {
        let blocker = dir
            .ancestors()
            .find_map(|ancestor| Some((ancestor, fs::metadata(ancestor).ok()?)));
        match blocker {
            Some((file, metadata)) if !metadata.is_dir() => io::Error::new(
                io::ErrorKind::NotADirectory,
                format!("{} is not a directory", file.display()),
            ),
            _ => error,
        }
    })
}

#[cfg(unix)]
fn open_staging_with(path: &Path, permissions: &fs::Permissions) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    open_staging(
        path,
        fs::OpenOptions::new().mode(permissions.mode() & 0o777),
    )
}

#[cfg(not(unix))]
fn open_staging_with(path: &Path, _permissions: &fs::Permissions) -> io::Result<File> {
    open_private_staging(path)
}

#[cfg(unix)]
fn open_private_staging(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    open_staging(path, fs::OpenOptions::new().mode(0o600))
}

#[cfg(not(unix))]
fn open_private_staging(path: &Path) -> io::Result<File> {
    open_staging(path, &mut fs::OpenOptions::new())
}

fn open_staging(path: &Path, options: &mut fs::OpenOptions) -> io::Result<File> {
    options.read(true).write(true).create_new(true).open(path)
}

fn truncated_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut out = String::with_capacity(name.len().min(STAGING_NAME_MAX));
    for char in name.chars() {
        if out.len().saturating_add(char.len_utf8()) > STAGING_NAME_MAX {
            break;
        }
        out.push(char);
    }
    out
}

fn staging_prefix(path: &Path) -> String {
    format!(".{}.", truncated_name(path))
}

fn sibling_dir(path: &Path) -> PathBuf {
    let verbatim_free = path.parent().map(dx_path_core::without_verbatim);
    match verbatim_free {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => PathBuf::from("."),
    }
}

#[inline]
#[must_use]
pub fn is_staging_sibling(target: &Path, candidate: &Path) -> bool {
    if candidate == target || sibling_dir(candidate) != sibling_dir(target) {
        return false;
    }
    let Some(name) = candidate.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let prefix = staging_prefix(target);
    name.len() > prefix.len().saturating_add(STAGING_SUFFIX.len())
        && name.starts_with(&prefix)
        && name.ends_with(STAGING_SUFFIX)
}

#[inline]
pub fn discard_file<Target>(target: Target)
where
    Target: AsRef<Path>,
{
    let path = target.as_ref();
    log_discard_error(path, fs::remove_file(path));
}

#[inline]
pub fn discard_dir<Target>(target: Target)
where
    Target: AsRef<Path>,
{
    let path = target.as_ref();
    log_discard_error(path, fs::remove_dir_all(path));
}

#[inline]
pub fn write_hint<Target, Content>(target: Target, content: Content)
where
    Target: AsRef<Path>,
    Content: AsRef<[u8]>,
{
    let path = target.as_ref();
    if let Err(error) = File::create(path).and_then(|mut file| file.write_all(content.as_ref())) {
        tracing::info!(path = %path.display(), %error, "cannot write hint file");
    }
}

fn log_discard_error(path: &Path, result: io::Result<()>) {
    if let Err(error) = result
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::info!(path = %path.display(), %error, "cannot remove scratch path");
    }
}

#[inline]
pub fn remove_stale_staging(target: &Path) {
    let parent = sibling_dir(target);
    let Ok(entries) = fs::read_dir(&parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_staging_sibling(target, &path) {
            continue;
        }
        let age = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok());
        if age.is_some_and(|elapsed| elapsed >= STALE_STAGING_AGE) {
            discard_file(&path);
        }
    }
}

#[inline]
pub fn follow_link(path: PathBuf) -> io::Result<PathBuf> {
    let link = fs::read_link(&path).ok();
    followed(path, link.as_deref())
}

#[inline]
pub fn followed(path: PathBuf, link: Option<&Path>) -> io::Result<PathBuf> {
    let Some(link) = link else {
        return Ok(path);
    };
    let target = path.with_file_name("").join(link);
    match fs::canonicalize(&target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(target),
        resolved => resolved,
    }
}

#[inline]
pub fn write_dx_file(path: &Path, content: &[u8]) -> io::Result<()> {
    write_staged(path, content, Durability::Synced)
}

#[inline]
pub fn write_user_file(path: &Path, content: &[u8]) -> io::Result<()> {
    write_dx_file(&follow_link(path.to_path_buf())?, content)
}

#[inline]
pub fn write_user_files(files: &[(&Path, &[u8])]) -> Result<(), (PathBuf, io::Error)> {
    let mut targets = Vec::with_capacity(files.len());
    for &(path, content) in files {
        targets.push((
            follow_link(path.to_path_buf()).map_err(blame(path))?,
            path,
            content,
        ));
    }
    let batch: Vec<(&Path, &[u8])> = targets
        .iter()
        .map(|(target, _, content)| (target.as_path(), *content))
        .collect();
    write_dx_files(&batch).map_err(|(failed, error)| {
        let named = targets
            .iter()
            .find(|(target, _, _)| *target == failed)
            .map_or_else(|| failed.clone(), |&(_, path, _)| path.to_path_buf());
        (named, error)
    })
}

#[inline]
pub fn write_scratch(path: &Path, content: &[u8]) -> io::Result<()> {
    write_staged(path, content, Durability::Unsynced)
}

#[must_use]
#[inline]
pub fn holds(path: &Path, content: &[u8]) -> bool {
    fs::read(path).is_ok_and(|found| found == content)
}

#[inline]
pub fn write_dx_files(files: &[(&Path, &[u8])]) -> Result<(), (PathBuf, io::Error)> {
    let mut staged = Vec::with_capacity(files.len());
    for &(path, content) in files {
        staged.push((path, stage(path, content).map_err(blame(path))?));
    }
    sync_staged(&staged)?;
    for (path, staging) in staged {
        persist(staging, path, Durability::Unsynced).map_err(blame(path))?;
    }
    #[cfg(unix)]
    {
        let dirs: BTreeSet<&Path> = files.iter().map(|&(path, _)| parent_dir(path)).collect();
        for dir in dirs {
            sync_dir(dir).map_err(blame(dir))?;
        }
    }
    Ok(())
}

fn blame(path: &Path) -> impl FnOnce(io::Error) -> (PathBuf, io::Error) + '_ {
    move |error| (path.to_owned(), error)
}

fn sync_staged(staged: &[(&Path, tempfile::NamedTempFile)]) -> Result<(), (PathBuf, io::Error)> {
    let per_worker = staged.len().div_ceil(SYNC_WORKERS).max(1);
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(SYNC_WORKERS);
        for chunk in staged.chunks(per_worker) {
            workers.push(scope.spawn(move || {
                chunk.iter().try_for_each(|(path, staging)| {
                    sync_outcome(flush(staging.as_file())).map_err(blame(path))
                })
            }));
        }
        workers.into_iter().try_for_each(|worker| {
            worker
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    })
}

fn write_staged(path: &Path, content: &[u8], durability: Durability) -> io::Result<()> {
    persist(stage(path, content)?, path, durability)
}

fn stage(path: &Path, content: &[u8]) -> io::Result<tempfile::NamedTempFile> {
    let mut staging = staging_for(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode =
            fs::metadata(path).map_or(0o644, |metadata| metadata.permissions().mode() & 0o777);
        staging
            .as_file()
            .set_permissions(fs::Permissions::from_mode(mode))?;
    }
    staging.as_file_mut().write_all(content)?;
    Ok(staging)
}

fn persist(
    staging: tempfile::NamedTempFile,
    dest: &Path,
    durability: Durability,
) -> io::Result<()> {
    let sealed = seal(staging, durability)?;
    let target = long_path(dest)?;
    if let Err(refused) = sealed.persist(&target) {
        if !cfg!(windows) || !is_read_only_file(&target) {
            return Err(refused.error);
        }
        dx_tool_sys::fs::make_writable(&target);
        refused.path.persist(&target).map_err(|err| err.error)?;
    }
    #[cfg(unix)]
    {
        if matches!(durability, Durability::Synced) {
            sync_parent(dest)?;
        }
    }
    Ok(())
}

fn is_read_only_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().readonly())
}

fn seal(
    staging: tempfile::NamedTempFile,
    durability: Durability,
) -> io::Result<tempfile::TempPath> {
    if matches!(durability, Durability::Synced) {
        sync_outcome(flush(staging.as_file()))?;
    }
    Ok(staging.into_temp_path())
}

fn flush(file: &File) -> io::Result<()> {
    if SKIP_FLUSHES.load(Ordering::Relaxed) {
        return Ok(());
    }
    file.sync_all()
}

fn sync_outcome(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if cannot_sync(&error) => Ok(()),
        other => other,
    }
}

#[cfg(unix)]
fn dir_sync_outcome(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(()),
        other => sync_outcome(other),
    }
}

fn cannot_sync(error: &io::Error) -> bool {
    const APPLE_ENOTSUP: i32 = 45;
    error.kind() == io::ErrorKind::Unsupported
        || (cfg!(target_vendor = "apple") && error.raw_os_error() == Some(APPLE_ENOTSUP))
}

#[cfg(unix)]
fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|candidate| !candidate.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> io::Result<()> {
    sync_dir(parent_dir(path))
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    match File::open(dir) {
        Ok(dir) => dir_sync_outcome(flush(&dir)),
        Err(_) => Ok(()),
    }
}

pub(crate) fn open_source(src: &Path) -> io::Result<File> {
    if fs::metadata(src).is_ok_and(|meta| meta.is_dir()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("cannot copy {}: it is a directory", src.display()),
        ));
    }
    let file = File::open(src).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot open {}: {error}", src.display()),
        )
    })?;
    Ok(file)
}

pub(crate) fn persist_copy(
    mut source: File,
    mut staging: tempfile::NamedTempFile,
    dest: &Path,
    durability: Durability,
) -> io::Result<()> {
    let _unused = io::copy(&mut source, staging.as_file_mut())?;
    let executable = dx_os_sys_core::fs::is_executable(&source.metadata()?);
    dx_os_sys_core::fs::set_file_executable(staging.as_file(), executable)?;
    persist(staging, dest, durability)
}

#[inline]
pub fn copy_atomic(src: &Path, dest: &Path) -> io::Result<()> {
    let source = open_source(src)?;
    persist_copy(source, staging_for(dest)?, dest, Durability::Synced)
}

#[inline]
pub fn copy_scratch(src: &Path, dest: &Path) -> io::Result<()> {
    let source = open_source(src)?;
    persist_copy(source, staging_for(dest)?, dest, Durability::Unsynced)
}

#[cfg(windows)]
fn long_path(path: &Path) -> io::Result<PathBuf> {
    use std::path::absolute;
    Ok(dx_path_core::verbatim(&absolute(path)?))
}

#[cfg(not(windows))]
fn long_path(path: &Path) -> io::Result<PathBuf> {
    Ok(path.to_owned())
}

#[cfg(test)]
pub(crate) mod test_util {
    use std::fs;
    use std::path::Path;

    #[cfg(unix)]
    pub(crate) fn chmod(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    pub(crate) fn make_read_only(path: &Path) {
        let mut permissions = fs::metadata(path).expect("metadata").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("read-only");
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
