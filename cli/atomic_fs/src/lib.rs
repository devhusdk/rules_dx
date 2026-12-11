pub mod commit;
pub mod json;
pub mod lease;
pub mod managed;
pub mod path_io;

use core::time::Duration;
#[cfg(unix)]
use std::collections::BTreeSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg(test)]
use dx_testing::CommandExt as _;
pub use managed::{
    EntryKind, LinkPolicy, Mechanism, PointerKind, classify, create_pointer, materialize_file,
    materialize_file_with, remove_managed, replace_pointer,
};
#[cfg(test)]
use std::env;
use std::fs;
#[cfg(test)]
use std::process;
#[cfg(test)]
use std::sync::mpsc;
use std::thread;
#[cfg(test)]
use std::time;

const STAGING_SUFFIX: &str = ".tmp";
const STAGING_NAME_MAX: usize = 200;

const STALE_STAGING_AGE: Duration = Duration::from_hours(1);

pub const LOCK_POLL: Duration = Duration::from_millis(50);

const SYNC_WORKERS: usize = 32;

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
    let parent = path
        .parent()
        .filter(|candidate| !candidate.as_os_str().is_empty());
    if let Some(dir) = parent {
        fs::create_dir_all(long_path(dir)?)?;
    }
    tempfile::Builder::new()
        .prefix(&staging_prefix(path))
        .suffix(STAGING_SUFFIX)
        .tempfile_in(long_path(parent.unwrap_or_else(|| Path::new(".")))?)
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
    let verbatim_free = path.parent().map(dx_path::without_verbatim);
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
    if let Err(error) = fs::write(path, content) {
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
pub fn write_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    write_staged(path, content, Durability::Synced)
}

#[inline]
pub fn write_scratch(path: &Path, content: &[u8]) -> io::Result<()> {
    write_staged(path, content, Durability::Unsynced)
}

#[inline]
pub fn write_atomic_all(files: &[(&Path, &[u8])]) -> Result<(), (PathBuf, io::Error)> {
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
                    sync_outcome(staging.as_file().sync_all()).map_err(blame(path))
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
    use std::io::Write as _;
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
    staging.write_all(content)?;
    Ok(staging)
}

fn persist(
    staging: tempfile::NamedTempFile,
    dest: &Path,
    durability: Durability,
) -> io::Result<()> {
    let sealed = seal(staging, durability)?;
    sealed.persist(long_path(dest)?).map_err(|err| err.error)?;
    #[cfg(unix)]
    {
        if matches!(durability, Durability::Synced) {
            sync_parent(dest)?;
        }
    }
    Ok(())
}

fn seal(
    staging: tempfile::NamedTempFile,
    durability: Durability,
) -> io::Result<tempfile::TempPath> {
    if matches!(durability, Durability::Synced) {
        sync_outcome(staging.as_file().sync_all())?;
    }
    Ok(staging.into_temp_path())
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
        Ok(dir) => dir_sync_outcome(dir.sync_all()),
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let executable = source.metadata()?.permissions().mode() & 0o111 != 0;
        let bits = if executable { 0o755 } else { 0o644 };
        staging
            .as_file()
            .set_permissions(fs::Permissions::from_mode(bits))?;
    }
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
    Ok(dx_path::verbatim(&absolute(path)?))
}

#[cfg(not(windows))]
fn long_path(path: &Path) -> io::Result<PathBuf> {
    Ok(path.to_owned())
}

#[inline]
pub fn lock_exclusive(file: &File, timeout: Duration) -> Result<(), fs::TryLockError> {
    lock_exclusive_waiting(file, timeout, &mut || {})
}

fn lock_exclusive_waiting(
    file: &File,
    timeout: Duration,
    on_wait: &mut dyn FnMut(),
) -> Result<(), fs::TryLockError> {
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed() >= timeout {
                    return Err(fs::TryLockError::WouldBlock);
                }
                on_wait();
                thread::sleep(LOCK_POLL);
            }
            Err(other) => return Err(other), // LCOV_EXCL_LINE - reason: non-contention lock error, issue: 1381
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_entries(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("list dir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn copy_of_a_directory_names_the_source() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let src = scratch.path().join("tree");
        fs::create_dir_all(&src).expect("dir");
        let dest = scratch.path().join("out").join("copy");
        for result in [copy_atomic(&src, &dest), copy_scratch(&src, &dest)] {
            let error = result.expect_err("a directory is not a file");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            assert!(error.to_string().contains("tree"), "{error}");
        }
        assert!(!dest.exists());
    }

    #[test]
    fn write_atomic_all_writes_every_file_and_leaves_no_staging() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let root = scratch.path();
        fs::write(root.join("old.txt"), "before").expect("seed");
        let names: Vec<PathBuf> = (0..40)
            .map(|index| {
                root.join(format!("d{}", index % 3))
                    .join(format!("{index}.txt"))
            })
            .chain([root.join("old.txt")])
            .collect();
        let files: Vec<(&Path, &[u8])> = names
            .iter()
            .map(|path| (path.as_path(), path.as_os_str().as_encoded_bytes()))
            .collect();
        write_atomic_all(&files).expect("write all");
        for &(path, content) in &files {
            assert_eq!(fs::read(path).expect("read"), content);
        }
        for dir in ["d0", "d1", "d2"] {
            assert!(
                dir_entries(&root.join(dir))
                    .iter()
                    .all(|name| !name.ends_with(STAGING_SUFFIX)),
                "{dir}"
            );
        }
        write_atomic_all(&[]).expect("nothing to write");
    }

    #[test]
    fn write_atomic_all_names_the_file_it_cannot_write() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let blocker = scratch.path().join("file");
        fs::write(&blocker, "x").expect("seed");
        let bad = blocker.join("under");
        let good = scratch.path().join("good");
        let (path, _error) =
            write_atomic_all(&[(&good, b"g"), (&bad, b"b")]).expect_err("parent is a file");
        assert_eq!(path, bad);
        assert!(!good.exists(), "nothing lands when staging fails");
    }

    #[test]
    fn bare_file_names_share_a_directory_with_their_staging_files() {
        let target = Path::new("a.txt");
        assert!(is_staging_sibling(target, Path::new("./.a.txt.x1y2z3.tmp")));
        assert!(is_staging_sibling(target, Path::new(".a.txt.x1y2z3.tmp")));
        assert!(is_staging_sibling(
            Path::new("./a.txt"),
            Path::new(".a.txt.x1y2z3.tmp")
        ));
        assert!(!is_staging_sibling(
            target,
            Path::new("sub/.a.txt.x1y2z3.tmp")
        ));
    }

    #[test]
    fn discard_removes_present_and_accepts_missing_paths() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let file = scratch.path().join("a.bin");
        let dir = scratch.path().join("tree");
        fs::write(&file, b"x").expect("seed file");
        fs::create_dir_all(dir.join("nested")).expect("seed dir");
        fs::write(dir.join("nested").join("b.bin"), b"y").expect("seed nested");
        discard_file(&file);
        discard_dir(&dir);
        assert!(!file.exists());
        assert!(!dir.exists());
        discard_file(&file);
        discard_dir(&dir);
    }

    #[test]
    fn write_hint_writes_and_tolerates_a_missing_parent() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let file = scratch.path().join("holder");
        write_hint(&file, "label");
        assert_eq!(fs::read_to_string(&file).expect("read hint"), "label");
        let orphan = scratch.path().join("missing").join("holder");
        write_hint(&orphan, "label");
        assert!(!orphan.exists());
    }

    #[test]
    fn staged_file_commit_replaces_dest() {
        use std::io::Write as _;
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let dest = scratch.path().join("out").join("a.bin");
        write_atomic(&dest, b"old").expect("seed");
        let mut staged = StagedFile::create(&dest).expect("stage");
        staged.file_mut().write_all(b"new").expect("write");
        assert_eq!(fs::read(&dest).expect("read"), b"old");
        staged.commit().expect("commit");
        assert_eq!(fs::read(&dest).expect("read"), b"new");
        assert_eq!(
            dir_entries(&scratch.path().join("out")),
            vec!["a.bin".to_owned()]
        );
    }

    #[test]
    fn staged_file_commit_as_names_dest_after_writing() {
        use std::io::Write as _;
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let first = StagedFile::create(&scratch.path().join(".layer")).expect("stage");
        let mut second = StagedFile::create(&scratch.path().join(".layer")).expect("stage");
        assert_ne!(first.path(), second.path());
        assert_eq!(
            first.path().parent(),
            Some(dx_path::verbatim(scratch.path()).as_path())
        );
        drop(first);
        second.file_mut().write_all(b"blob").expect("write");
        let dest = scratch.path().join("abc");
        second.commit_as(&dest).expect("commit");
        assert_eq!(fs::read(&dest).expect("read"), b"blob");
        assert_eq!(dir_entries(scratch.path()), vec!["abc".to_owned()]);
    }

    #[cfg(target_os = "linux")]
    fn open_paths() -> Vec<PathBuf> {
        fs::read_dir("/proc/self/fd")
            .expect("list fds")
            .filter_map(|entry| fs::read_link(entry.expect("fd").path()).ok())
            .collect()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn seal_closes_the_write_handle_before_the_rename() {
        use std::io::Write as _;
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        for durability in [Durability::Synced, Durability::Unsynced] {
            let mut staging = staging_for(&scratch.path().join("tool")).expect("stage");
            staging.write_all(b"tool bytes\n").expect("write");
            let path = staging.path().canonicalize().expect("canonical");
            assert!(open_paths().contains(&path));
            let sealed = seal(staging, durability).expect("seal");
            assert!(!open_paths().contains(&path));
            assert_eq!(fs::read(&sealed).expect("read"), b"tool bytes\n");
        }
    }

    #[test]
    fn staged_file_drop_leaves_no_sibling() {
        use std::io::Write as _;
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let dest = scratch.path().join("a.bin");
        let mut staged = StagedFile::create(&dest).expect("stage");
        staged.file_mut().write_all(b"partial").expect("write");
        drop(staged);
        assert_eq!(dir_entries(scratch.path()), Vec::<String>::new());
    }

    #[test]
    fn writes_and_overwrites_without_stray_staging_files() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-").unwrap();
        let dir = scratch.path().to_path_buf();
        let nested = dir.join("sub").join("a.txt");
        assert_eq!(
            fs::read(&nested).map_err(|error| error.kind()),
            Err(io::ErrorKind::NotFound)
        );
        write_atomic(&nested, b"hello\n").expect("write");
        assert_eq!(fs::read(&nested).expect("read back"), b"hello\n");
        let entries: Vec<_> = fs::read_dir(dir.join("sub"))
            .expect("list target dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(entries, vec!["a.txt".to_owned()]);
        write_atomic(&nested, b"updated\n").expect("overwrite");
        assert_eq!(fs::read(&nested).expect("read overwrite"), b"updated\n");
        let after: Vec<_> = fs::read_dir(dir.join("sub"))
            .expect("list target dir after overwrite")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(after, vec!["a.txt".to_owned()]);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn creates_parent_directories() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-parents-").unwrap();
        let nested = scratch.path().join("a").join("b").join("c.txt");
        write_atomic(&nested, b"deep\n").expect("deep write");
        assert_eq!(fs::read(&nested).expect("deep read"), b"deep\n");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn bare_name_stages_in_current_directory() {
        if env::var_os("DX_ATOMIC_FS_BARE_CHILD").is_some() {
            let bare = PathBuf::from("dx-atomic-fs-bare-tmp.txt");
            write_atomic(&bare, b"bare\n").expect("bare write");
            assert_eq!(fs::read(&bare).expect("bare read"), b"bare\n");
            fs::remove_file(&bare).expect("bare cleanup");
            fs::write("dx-atomic-fs-bare-child-ok", b"ok").expect("sentinel");
            return;
        }
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-bare-").unwrap();
        let original = env::current_dir().expect("cwd");
        let spawn = || {
            process::Command::new(env::current_exe().expect("test binary"))
                .args(["tests::bare_name_stages_in_current_directory", "--exact"])
                .current_dir(scratch.path())
                .env("DX_ATOMIC_FS_BARE_CHILD", "run")
                .run_output()
                .expect("spawn bare-path child")
        };
        let ok = spawn();
        assert!(ok.status.success(), "{ok:?}");
        assert!(
            scratch.path().join("dx-atomic-fs-bare-child-ok").exists(),
            "child ran the assertions"
        );
        assert_eq!(env::current_dir().expect("cwd"), original);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn preserves_existing_mode_on_overwrite() {
        {
            use std::os::unix::fs::PermissionsExt as _;
            let scratch = dx_test_scratch::scratch("dx-atomic-fs-mode-").unwrap();
            let executable = scratch.path().join("run.sh");
            write_atomic(&executable, b"echo hi\n").expect("create executable");
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).expect("chmod 755");
            write_atomic(&executable, b"echo updated\n").expect("overwrite executable");
            assert_eq!(fs::read(&executable).expect("read back"), b"echo updated\n");
            assert_eq!(
                fs::metadata(&executable)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o755
            );
            let private = scratch.path().join("secret.txt");
            write_atomic(&private, b"secret\n").expect("create private");
            fs::set_permissions(&private, fs::Permissions::from_mode(0o600)).expect("chmod 600");
            write_atomic(&private, b"rotated\n").expect("overwrite private");
            assert_eq!(fs::read(&private).expect("read back"), b"rotated\n");
            assert_eq!(
                fs::metadata(&private)
                    .expect("metadata")
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            let crlf = scratch.path().join("crlf.txt");
            write_atomic(&crlf, b"line\r\n").expect("create crlf");
            write_atomic(&crlf, b"updated\r\n").expect("overwrite crlf");
            assert_eq!(fs::read(&crlf).expect("read back"), b"updated\r\n");
            scratch.close().expect("cleanup");
        }
    }

    #[test]
    fn copies_replace_the_destination() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-bytes-").unwrap();
        let src = scratch.path().join("src.bin");
        fs::write(&src, b"payload\n").expect("write src");
        let dest = scratch.path().join("dest.bin");
        copy_atomic(&src, &dest).expect("copy");
        copy_atomic(&src, &dest).expect("copy over");
        assert_eq!(fs::read(&dest).expect("read dest"), b"payload\n");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn round_trips_bytes() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-bytes-").unwrap();
        let target = scratch.path().join("roundtrip.txt");
        write_atomic(&target, b"hello\n").expect("write");
        assert_eq!(fs::read(&target).expect("read back"), b"hello\n");
        write_atomic(&target, b"updated\r\n").expect("overwrite crlf");
        assert_eq!(fs::read(&target).expect("read back"), b"updated\r\n");
        write_atomic(&target, b"no-newline").expect("overwrite bare");
        assert_eq!(fs::read(&target).expect("read back"), b"no-newline");
        scratch.close().expect("cleanup");
    }

    #[cfg(unix)]
    fn chmod(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    #[test]
    #[cfg(unix)]
    fn writes_into_a_directory_it_cannot_read() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-write-only-dir-").unwrap();
        let dir = scratch.path().join("drop");
        fs::create_dir_all(&dir).expect("mkdir");
        chmod(&dir, 0o300);
        let target = dir.join("out.txt");
        let first = write_atomic(&target, b"first\n");
        let second = write_atomic(&target, b"second\n");
        chmod(&dir, 0o755);
        first.expect("create in write-only dir");
        second.expect("replace in write-only dir");
        assert_eq!(fs::read(&target).expect("read back"), b"second\n");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_filesystem_that_cannot_sync_counts_as_synced() {
        sync_outcome(Ok(())).expect("sync outcome is ok");
        sync_outcome(Err(io::ErrorKind::Unsupported.into())).expect("sync outcome is ok");
        let failed = sync_outcome(Err(io::ErrorKind::Other.into())).expect_err("other errors stay");
        assert_eq!(failed.kind(), io::ErrorKind::Other);
        assert_eq!(
            cannot_sync(&io::Error::from_raw_os_error(45)),
            cfg!(target_vendor = "apple")
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_directory_that_cannot_sync_counts_as_synced() {
        dir_sync_outcome(Ok(())).expect("sync outcome is ok");
        dir_sync_outcome(Err(io::ErrorKind::InvalidInput.into())).expect("sync outcome is ok");
        dir_sync_outcome(Err(io::ErrorKind::Unsupported.into())).expect("sync outcome is ok");
        let failed =
            dir_sync_outcome(Err(io::ErrorKind::Other.into())).expect_err("other errors stay");
        assert_eq!(failed.kind(), io::ErrorKind::Other);
    }

    #[test]
    fn write_scratch_replaces_and_keeps_the_mode() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-scratch-").unwrap();
        let target = scratch.path().join("mirror").join("a.txt");
        write_scratch(&target, b"first\n").expect("create");
        write_scratch(&target, b"second\n").expect("replace");
        assert_eq!(fs::read(&target).expect("read back"), b"second\n");
        assert_eq!(names_in(&scratch.path().join("mirror")), ["a.txt"]);
        #[cfg(unix)]
        assert_eq!(mode_of(&target), 0o644);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn staging_file_is_a_staging_sibling() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-staging-sibling-").unwrap();
        let dir = scratch.path().to_path_buf();
        let target = long_path(&dir.join("out.sarif")).expect("long path");
        let staging = staging_for(&target).expect("staging");
        assert!(is_staging_sibling(&target, staging.path()));
    }

    #[test]
    fn is_staging_sibling_rejects_other_files() {
        let target = Path::new("/w/out.sarif");
        assert!(!is_staging_sibling(target, target));
        assert!(!is_staging_sibling(
            target,
            Path::new("/w/sub/.out.sarif.abc.tmp")
        ));
        assert!(!is_staging_sibling(target, Path::new("/w/.other.x.tmp")));
        assert!(!is_staging_sibling(target, Path::new("/w/.tmpabc")));
        assert!(is_staging_sibling(
            target,
            Path::new("/w/.out.sarif.abc.tmp")
        ));
    }

    #[test]
    fn truncated_name_cuts_on_a_char_boundary() {
        let name = format!("a{}", "\u{e9}".repeat(150));
        let cut = truncated_name(Path::new(&name));
        assert_eq!(cut.len(), STAGING_NAME_MAX - 1);
        assert!(name.starts_with(&cut));
    }

    #[test]
    fn a_path_without_a_file_name_is_not_a_staging_sibling() {
        assert!(!is_staging_sibling(Path::new("/w/out"), Path::new("/w/..")));
    }

    #[test]
    fn remove_stale_staging_ignores_bare_and_missing_parents() {
        remove_stale_staging(Path::new("bare-name-without-parent"));
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-stale-missing-").unwrap();
        remove_stale_staging(&scratch.path().join("missing").join("file"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn a_very_long_file_name_still_writes() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-long-name-").unwrap();
        let dir = scratch.path().to_path_buf();
        let target = dir.join("n".repeat(250));
        write_atomic(&target, b"x").expect("write");
        assert_eq!(fs::read(&target).expect("read"), b"x");
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("list dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn copy_atomic_restages_a_read_only_source() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-ro-").unwrap();
        let src = scratch.path().join("src.txt");
        fs::write(&src, b"payload\n").expect("write src");
        let mut permissions = fs::metadata(&src).expect("metadata").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&src, permissions).expect("read-only source");
        let out = scratch.path().join("out");
        let dest = out.join("dest.txt");
        copy_atomic(&src, &dest).expect("first copy");
        copy_atomic(&src, &dest).expect("second copy");
        assert_eq!(fs::read(&dest).expect("read dest"), b"payload\n");
        #[cfg(unix)]
        assert_eq!(mode_of(&dest), 0o644);
        assert_eq!(names_in(&out), vec!["dest.txt".to_owned()]);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn copy_atomic_keeps_exec_bit_as_0755() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-exec-").unwrap();
        let src = scratch.path().join("tool");
        fs::write(&src, b"tool bytes\n").expect("write src");
        chmod(&src, 0o555);
        let dest = scratch.path().join("staged-tool");
        copy_atomic(&src, &dest).expect("first copy");
        copy_atomic(&src, &dest).expect("second copy");
        assert_eq!(fs::read(&dest).expect("read dest"), b"tool bytes\n");
        assert_eq!(mode_of(&dest), 0o755);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn copy_atomic_replaces_a_read_only_dest() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-dest-").unwrap();
        let src = scratch.path().join("src.txt");
        fs::write(&src, b"new\n").expect("write src");
        let dest = scratch.path().join("dest.txt");
        fs::write(&dest, b"old\n").expect("write dest");
        chmod(&dest, 0o444);
        copy_atomic(&src, &dest).expect("replace read-only dest");
        assert_eq!(fs::read(&dest).expect("read dest"), b"new\n");
        assert_eq!(mode_of(&dest), 0o644);
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn copy_scratch_replaces_a_read_only_dest_and_keeps_the_exec_bit() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-scratch-").unwrap();
        let src = scratch.path().join("tool");
        fs::write(&src, b"tool\n").expect("write src");
        chmod(&src, 0o555);
        let out = scratch.path().join("out");
        fs::create_dir_all(&out).expect("mkdir out");
        let dest = out.join("tool");
        fs::write(&dest, b"old\n").expect("write dest");
        chmod(&dest, 0o444);
        copy_scratch(&src, &dest).expect("replace read-only dest");
        assert_eq!(fs::read(&dest).expect("read dest"), b"tool\n");
        assert_eq!(mode_of(&dest), 0o755);
        assert_eq!(names_in(&out), vec!["tool".to_owned()]);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn copy_atomic_missing_source_leaves_no_staging_file() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-missing-").unwrap();
        let out = scratch.path().join("out");
        fs::create_dir_all(&out).expect("mkdir out");
        let err = copy_atomic(&scratch.path().join("absent"), &out.join("dest"))
            .expect_err("missing source");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(names_in(&out), Vec::<String>::new());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn remove_stale_staging_keeps_fresh_and_unrelated_files() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-stale-").unwrap();
        let dir = scratch.path();
        let target = dir.join("bazel");
        let old = dir.join(".bazel.abc.tmp");
        for name in [
            ".bazel.abc.tmp",
            ".bazel.fresh.tmp",
            ".other.abc.tmp",
            ".bashrc",
        ] {
            fs::write(dir.join(name), b"x").expect("write");
        }
        let long_ago = time::SystemTime::now() - Duration::from_hours(2);
        File::options()
            .write(true)
            .open(&old)
            .expect("open old")
            .set_modified(long_ago)
            .expect("age old");
        remove_stale_staging(&target);
        assert_eq!(
            names_in(dir),
            [".bashrc", ".bazel.fresh.tmp", ".other.abc.tmp"]
        );
        scratch.close().expect("cleanup");
    }

    fn open_lock_file(path: &Path) -> File {
        use std::fs::OpenOptions;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .expect("open lock file")
    }

    #[test]
    fn lock_exclusive_acquires_uncontended() {
        let _holding = dx_testing::holding();
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-lock-").unwrap();
        let path = scratch.path().join(".commit.lock");
        let file = open_lock_file(&path);
        lock_exclusive(&file, Duration::from_secs(10)).expect("acquire");
        drop(file);
        let next = open_lock_file(&path);
        lock_exclusive(&next, Duration::from_secs(10)).expect("reacquire after release");
        drop(next);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn lock_exclusive_times_out_while_held() {
        let _holding = dx_testing::holding();
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-lock-busy-").unwrap();
        let path = scratch.path().join(".commit.lock");
        let held = open_lock_file(&path);
        lock_exclusive(&held, Duration::from_secs(10)).expect("hold lock");
        let waiter = open_lock_file(&path);
        assert!(matches!(
            lock_exclusive(&waiter, Duration::ZERO),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(held);
        drop(waiter);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn lock_exclusive_waits_then_acquires() {
        let _holding = dx_testing::holding();
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-lock-wait-").unwrap();
        let path = scratch.path().join(".commit.lock");
        let held = open_lock_file(&path);
        lock_exclusive(&held, Duration::from_secs(10)).expect("hold lock");
        let waiter_path = path;
        let (blocked, waiting) = mpsc::channel();
        let waiter = thread::spawn(move || {
            let file = open_lock_file(&waiter_path);
            let mut waits: u32 = 0;
            lock_exclusive_waiting(&file, Duration::from_secs(30), &mut || {
                waits += 1;
                blocked.send(()).expect("the test is listening");
            })
            .expect("waiter acquires");
            waits
        });
        waiting
            .recv_timeout(Duration::from_secs(30))
            .expect("waiter blocks on the held lock");
        drop(held);
        assert!(waiter.join().expect("waiter thread") >= 1);
        scratch.close().expect("cleanup");
    }

    #[test]
    fn copy_errors_name_the_missing_source() {
        let scratch = dx_test_scratch::scratch("dx-atomic-fs-copy-missing-").unwrap();
        let missing = scratch.path().join("no-such-source.bin");
        let dest = scratch.path().join("dest.bin");
        for error in [
            copy_atomic(&missing, &dest).expect_err("missing source"),
            copy_scratch(&missing, &dest).expect_err("missing source"),
        ] {
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert!(error.to_string().contains("no-such-source.bin"), "{error}");
        }
        scratch.close().expect("cleanup");
    }
}
