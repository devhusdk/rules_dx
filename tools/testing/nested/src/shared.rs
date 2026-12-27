use std::fs;
use std::fs::{DirEntry, File, TryLockError};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::time::SystemTime;

pub const DEFAULT_LIMIT: u64 = 32 << 30i32;
pub const TRASH: &str = "_trash";
const LOCK: &str = ".lock";
const LEASES: &str = "leases";

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Holds {
    pub downloads: PathBuf,
    pub fetched: PathBuf,
    pub install: PathBuf,
    pub output: PathBuf,
}

#[derive(Debug)]
pub struct Lease {
    _lock: File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Shares {
    pub disk_cache: u64,
    pub downloads: u64,
    pub install: u64,
    pub repo_contents: u64,
}

impl Shares {
    #[must_use]
    #[inline]
    pub const fn of(limit: u64) -> Self {
        Self {
            disk_cache: limit >> 2i32,
            downloads: limit >> 3i32,
            install: limit >> 3i32,
            repo_contents: limit >> 1i32,
        }
    }
}

#[must_use]
#[inline]
pub const fn default_limit(disk: u64) -> u64 {
    let quarter = disk >> 2i32;
    if quarter < DEFAULT_LIMIT {
        quarter
    } else {
        DEFAULT_LIMIT
    }
}

#[inline]
pub fn lease(root: &Path, limit: u64, holds: &Holds) -> Result<Lease, String> {
    let leases = root.join(LEASES);
    fs::create_dir_all(&leases)
        .map_err(|error| format!("cannot create {}: {error}", leases.display()))?;
    let guard_path = root.join(LOCK);
    let guard = open(&guard_path)?;
    guard
        .lock()
        .map_err(|error| format!("cannot lock {}: {error}", guard_path.display()))?;
    let mut held = running(&leases);
    let nanos = epoch_nanos();
    let name = format!("{nanos}-{}", process::id());
    let lock_path = leases.join(format!("{name}.lock"));
    let lock = open(&lock_path)?;
    lock.try_lock()
        .map_err(|error| format!("cannot lock {}: {error}", lock_path.display()))?;
    let record = leases.join(&name);
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("{} is not UTF-8", path.display()))
    };
    let lines = [
        nanos.to_string(),
        text(&holds.install)?,
        text(&holds.downloads)?,
        text(&holds.fetched)?,
        text(&holds.output)?,
    ];
    fs::write(&record, lines.join("\n"))
        .map_err(|error| format!("cannot write {}: {error}", record.display()))?;
    held.push(holds.clone());
    sweep_outputs(root, &held, &name);
    evict(root, Shares::of(limit).install, &held, &name);
    guard
        .unlock()
        .map_err(|error| format!("cannot unlock {}: {error}", guard_path.display()))?;
    drop(guard);
    empty_trash(root);
    Ok(Lease { _lock: lock })
}

pub(crate) fn epoch_nanos() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
        })
}

pub(crate) fn open(path: &Path) -> Result<File, String> {
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))
}

fn running(leases: &Path) -> Vec<Holds> {
    let mut held = Vec::new();
    for entry in fs::read_dir(leases).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "lock") {
            continue;
        }
        let record = path.with_extension("");
        let Ok(lock) = File::options().write(true).open(&path) else {
            continue;
        };
        match lock.try_lock() {
            Ok(()) => {
                drop(lock);
                for stale in [&record, &path] {
                    if let Err(error) = fs::remove_file(stale)
                        && error.kind() != ErrorKind::NotFound
                    {
                        warn(&format!(
                            "nested bazel: cannot remove {}: {error}",
                            stale.display()
                        ));
                    }
                }
            }
            Err(TryLockError::WouldBlock) => held.extend(read_record(&record)),
            Err(TryLockError::Error(error)) => {
                warn(&format!(
                    "nested bazel: cannot probe {}: {error}",
                    path.display()
                ));
            }
        }
    }
    held
}

fn read_record(path: &Path) -> Option<Holds> {
    parse_record(&fs::read_to_string(path).ok()?)
}

fn parse_record(text: &str) -> Option<Holds> {
    let mut lines = text.lines();
    let _nanos: u64 = lines.next()?.parse().ok()?;
    let mut next = || lines.next().map(PathBuf::from);
    let install = next()?;
    let downloads = next()?;
    let fetched = next()?;
    let output = next().unwrap_or_default();
    Some(Holds {
        downloads,
        fetched,
        install,
        output,
    })
}

pub(crate) fn outputs(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut outputs = Vec::new();
    for file in listed(&root.join(LEASES))? {
        let path = file.path();
        if path.extension().is_some_and(|ext| ext == "lock") {
            continue;
        }
        if let Some(text) = found(&path, fs::read_to_string(&path))? {
            outputs.extend(parse_record(&text).map(|held| held.output));
        }
    }
    Ok(outputs)
}

pub(crate) fn listed(dir: &Path) -> Result<Vec<DirEntry>, String> {
    let entries = fs::read_dir(dir).and_then(Iterator::collect::<io::Result<Vec<_>>>);
    Ok(found(dir, entries)?.unwrap_or_default())
}

pub(crate) fn found<T>(path: &Path, read: io::Result<T>) -> Result<Option<T>, String> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

#[must_use]
#[inline]
pub fn usage(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => stack.push(entry.path()),
                Ok(meta) => total = total.saturating_add(meta.len()),
                Err(_) => {}
            }
        }
    }
    total
}

fn sweep_outputs(root: &Path, held: &[Holds], tag: &str) {
    let trash = root.join(TRASH);
    for (index, path) in dirs(&root.join(crate::OUTPUT_ROOTS))
        .into_iter()
        .filter(|path| !held.iter().any(|lease| lease.output == *path))
        .enumerate()
    {
        let moved = fs::create_dir_all(&trash)
            .and_then(|()| fs::rename(&path, trash.join(format!("{tag}-out-{index}"))));
        if let Err(error) = moved {
            warn(&format!(
                "nested bazel: cannot sweep {}: {error}",
                path.display()
            ));
        }
    }
}

fn evict(root: &Path, limit: u64, held: &[Holds], tag: &str) {
    let install = root.join(crate::INSTALL);
    let mut total = usage(&install);
    if total <= limit {
        return;
    }
    let mut entries: Vec<(SystemTime, PathBuf)> = dirs(&install)
        .into_iter()
        .filter(|path| !held.iter().any(|lease| lease.install == *path))
        .map(|path| (last_used(&path), path))
        .collect();
    entries.sort();
    let trash = root.join(TRASH);
    if let Err(error) = fs::create_dir_all(&trash) {
        warn(&format!(
            "nested bazel: cannot create {}: {error}",
            trash.display()
        ));
        return;
    }
    for (index, (_, path)) in entries.into_iter().enumerate() {
        if total <= limit {
            break;
        }
        let size = usage(&path);
        let evicted = dx_os_sys::fs::remove_install_base(&path, |dir| {
            move_entry(dir, &trash.join(format!("{tag}-{index}")))
                .map_err(|error| {
                    warn(&format!(
                        "nested bazel: cannot evict {}: {error}",
                        dir.display()
                    ));
                })
                .is_ok()
        });
        if evicted {
            total = total.saturating_sub(size);
        }
    }
}

pub(crate) fn move_entry(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        #[cfg(unix)]
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            use std::os::unix::fs::PermissionsExt as _;
            let meta = fs::symlink_metadata(from)?;
            if !meta.is_dir() {
                return Err(error);
            }
            let mode = meta.permissions().mode() | 0o200;
            fs::set_permissions(from, fs::Permissions::from_mode(mode))?;
            fs::rename(from, to)
        }
        result => result,
    }
}

fn empty_trash(root: &Path) {
    for path in dirs(&root.join(TRASH)) {
        remove(&path);
    }
}

#[inline]
pub fn remove(path: &Path) {
    if let Err(error) = dx_tool_sys::fs::remove_tree(path) {
        warn(&format!("nested bazel: {error}"));
    }
}

pub(crate) fn dirs(parent: &Path) -> Vec<PathBuf> {
    fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_dir()) && entry.file_name() != TRASH
        })
        .map(|entry| entry.path())
        .collect()
}

pub(crate) fn last_used(path: &Path) -> SystemTime {
    fs::symlink_metadata(path)
        .and_then(|meta| meta.modified())
        .map_or(SystemTime::UNIX_EPOCH, |time| time.min(SystemTime::now()))
}

#[inline]
pub fn warn(message: &str) {
    drop(writeln!(io::stderr().lock(), "{message}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;

    const DAY: Duration = Duration::from_hours(24);

    fn entry(root: &Path, rel: &str, bytes: u64, age: Duration) -> PathBuf {
        let dir = root.join(rel);
        fs::create_dir_all(&dir).expect("mkdir");
        let file = File::create(dir.join("f")).expect("create");
        file.set_len(bytes).expect("size");
        file.set_modified(back(age)).expect("mtime");
        backdate(&dir, age);
        dir
    }

    fn back(age: Duration) -> SystemTime {
        SystemTime::now().checked_sub(age).expect("past")
    }

    fn backdate(dir: &Path, age: Duration) {
        dx_test_scratch::set_modified(dir, back(age)).expect("dir mtime");
    }

    fn holds(root: &Path, install: &str) -> Holds {
        Holds {
            downloads: root.join("repository-cache"),
            fetched: root.join("repo-contents"),
            install: root.join("install").join(install),
            output: root.join("out").join(install),
        }
    }

    fn leases(root: &Path) -> usize {
        fs::read_dir(root.join(LEASES)).expect("leases").count()
    }

    #[test]
    fn a_small_disk_lowers_the_limit_of_the_shared_root() {
        assert_eq!(default_limit(64 << 30i32), 16 << 30i32);
        assert_eq!(default_limit(1 << 40i32), DEFAULT_LIMIT);
    }

    #[test]
    fn the_shares_split_the_limit_between_the_collectors() {
        let shares = Shares::of(DEFAULT_LIMIT);
        assert_eq!(
            shares,
            Shares {
                disk_cache: 8 << 30i32,
                downloads: 4 << 30i32,
                install: 4 << 30i32,
                repo_contents: 16 << 30i32,
            }
        );
        assert_eq!(
            shares.disk_cache + shares.downloads + shares.install + shares.repo_contents,
            DEFAULT_LIMIT
        );
    }

    #[test]
    fn eviction_drops_the_least_recently_used_install_bases_and_leaves_the_bazel_caches() {
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let oldest = entry(root, "install/old", 100, DAY * 3);
        let older = entry(root, "install/older", 100, DAY * 2);
        let fresh = entry(root, "install/new", 100, Duration::ZERO);
        let caches = [
            entry(root, "repo-contents/dx1/r", 100, DAY * 9),
            entry(
                root,
                "repository-cache/content_addressable/sha256/d",
                100,
                DAY * 9,
            ),
            entry(root, "disk-cache/ac", 100, DAY * 9),
        ];
        evict(root, 300, &[], "t");
        assert!(oldest.exists());
        evict(root, 200, &[], "t");
        assert!(!oldest.exists() && older.exists());
        evict(root, 100, &[], "u");
        assert!(!older.exists() && fresh.exists());
        assert!(caches.iter().all(|cache| cache.exists()));
        empty_trash(root);
        assert_eq!(usage(&root.join(crate::INSTALL)), 100);
    }

    #[cfg(unix)]
    #[test]
    fn eviction_moves_and_deletes_a_read_only_install_base() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let install = entry(root, "install/ro", 100, DAY);
        let fresh = entry(root, "install/new", 100, Duration::ZERO);
        fs::create_dir_all(install.join("sub")).expect("mkdir");
        backdate(&install.join("sub"), DAY);
        for (path, mode) in [
            (install.join("f"), 0o444),
            (install.join("sub"), 0o555),
            (install.clone(), 0o555),
        ] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
        }
        backdate(&install, DAY);
        evict(root, 100, &[], "t");
        assert!(!install.exists() && fresh.exists());
        empty_trash(root);
        assert_eq!(dirs(&root.join(TRASH)), Vec::<PathBuf>::new());
    }

    #[test]
    fn an_install_base_ages_by_its_directory_not_its_future_stamped_files() {
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let install = root.join("install/k");
        fs::create_dir_all(&install).expect("mkdir");
        let file = File::create(install.join("f")).expect("create");
        file.set_len(100).expect("size");
        file.set_modified(SystemTime::now() + DAY * 3650)
            .expect("mtime");
        drop(file);
        backdate(&install, DAY * 3);
        let fresh = entry(root, "install/new", 100, Duration::ZERO);
        evict(root, 100, &[], "t");
        assert!(!install.exists() && fresh.exists());
    }

    #[test]
    fn a_running_lease_and_the_starting_one_keep_their_install_bases() {
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let first_install = entry(root, "install/a", 100, DAY * 3);
        let unused = entry(root, "install/x", 100, DAY * 2);
        let own = entry(root, "install/b", 100, DAY * 4);
        let first = lease(root, u64::MAX, &holds(root, "a")).expect("lease");
        let second = lease(root, 0, &holds(root, "b")).expect("second lease");
        assert!(first_install.exists() && own.exists() && !unused.exists());
        assert_eq!(dirs(&root.join(TRASH)), Vec::<PathBuf>::new());
        assert_eq!(leases(root), 4);
        drop((first, second));
    }

    #[test]
    fn a_lease_whose_test_died_is_removed_and_holds_nothing() {
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let dead = holds(root, "a");
        let install = entry(root, "install/a", 100, Duration::ZERO);
        let leases_dir = root.join(LEASES);
        fs::create_dir_all(&leases_dir).expect("mkdir");
        drop(File::create(leases_dir.join("1-1.lock")).expect("lock file"));
        let record = [
            "1".to_owned(),
            dead.install.display().to_string(),
            dead.downloads.display().to_string(),
            dead.fetched.display().to_string(),
        ];
        fs::write(leases_dir.join("1-1"), record.join("\n")).expect("record");
        let _lease = lease(root, 0, &holds(root, "c")).expect("lease");
        assert!(!install.exists());
        assert_eq!(leases(root), 2);
    }

    #[test]
    fn a_starting_lease_sweeps_output_roots_no_running_test_holds_and_never_evicts_for_them() {
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let first = lease(root, u64::MAX, &holds(root, "a")).expect("lease");
        let live = entry(root, "out/a", 10_000, Duration::ZERO);
        let dead = entry(root, "out/dead", 10_000, Duration::ZERO);
        let install = entry(root, "install/x", 10_000, DAY);
        let second = lease(root, 8 * 15_000, &holds(root, "b")).expect("second lease");
        assert!(live.exists() && !dead.exists() && install.exists());
        drop((first, second));
    }

    #[test]
    fn an_interrupted_eviction_leaves_whole_entries_and_its_trash_is_emptied() {
        let dir = dx_test_scratch::tempdir("dx-tools-testing-shared-");
        let root = dir.path();
        let half = entry(root, "_trash/1-2-0/half", 100, DAY);
        let bazel_trash = entry(root, "repo-contents/dx1/_trash/x", 100, DAY * 9);
        let install = entry(root, "install/x", 100, DAY);
        let _lease = lease(root, u64::MAX, &holds(root, "a")).expect("lease");
        assert!(!half.exists() && bazel_trash.exists() && install.exists());
    }
}
