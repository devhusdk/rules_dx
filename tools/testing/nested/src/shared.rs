use core::fmt::Write as _;
use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::fs::Metadata;
use std::fs::{File, TryLockError};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::time::SystemTime;

pub const DEFAULT_LIMIT: u64 = 20 << 30i32;
pub const TRASH: &str = "_trash";
const LOCK: &str = ".lock";
const LEASES: &str = "leases";
const SIZES: &str = ".sizes";
const SLACK: Duration = Duration::from_secs(2);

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

#[derive(Debug)]
struct Held {
    holds: Holds,
    since: SystemTime,
}

impl Held {
    fn holds(&self, path: &Path, used: SystemTime) -> bool {
        path == self.holds.install
            || path == self.holds.output
            || path.starts_with(&self.holds.downloads)
            || (path.starts_with(&self.holds.fetched)
                && used
                    .checked_add(SLACK)
                    .is_some_and(|bound| bound >= self.since))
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
    let held = running(&leases);
    let since = SystemTime::now();
    let nanos = since
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
        });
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
    sweep_outputs(root, &held, &name);
    evict(root, limit, &held, &name);
    guard
        .unlock()
        .map_err(|error| format!("cannot unlock {}: {error}", guard_path.display()))?;
    drop(guard);
    empty_trash(root);
    Ok(Lease { _lock: lock })
}

fn open(path: &Path) -> Result<File, String> {
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))
}

fn running(leases: &Path) -> Vec<Held> {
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

fn read_record(path: &Path) -> Option<Held> {
    let text = fs::read_to_string(path).ok()?;
    let mut lines = text.lines();
    let since =
        SystemTime::UNIX_EPOCH.checked_add(Duration::from_nanos(lines.next()?.parse().ok()?))?;
    let mut next = || lines.next().map(PathBuf::from);
    let install = next()?;
    let downloads = next()?;
    let fetched = next()?;
    let output = next().unwrap_or_default();
    Some(Held {
        holds: Holds {
            downloads,
            fetched,
            install,
            output,
        },
        since,
    })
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

fn sweep_outputs(root: &Path, held: &[Held], tag: &str) {
    let trash = root.join(TRASH);
    for (index, path) in dirs(&root.join(crate::OUTPUT_ROOTS))
        .into_iter()
        .filter(|path| !held.iter().any(|lease| lease.holds.output == *path))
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

/// Measures each cached repository again only after Bazel renamed something into or out of it.
fn repository_sizes(root: &Path) -> HashMap<PathBuf, u64> {
    let index = root.join(SIZES);
    let text = fs::read_to_string(&index).unwrap_or_default();
    let known: HashMap<&str, (&str, u64)> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, ' ');
            let stamp = fields.next()?;
            let size = fields.next()?.parse().ok()?;
            Some((fields.next()?, (stamp, size)))
        })
        .collect();
    let mut sizes = HashMap::new();
    let mut lines = String::new();
    for parent in dirs(&root.join(crate::REPO_CONTENTS)) {
        for path in dirs(&parent) {
            let stamp = fs::symlink_metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|elapsed| elapsed.as_nanos().to_string());
            let relative = path.strip_prefix(root).ok().and_then(Path::to_str);
            let size = match (&stamp, relative) {
                (Some(stamp), Some(relative)) => {
                    let size = known
                        .get(relative)
                        .filter(|&&(seen, _)| seen == stamp)
                        .map_or_else(|| usage(&path), |&(_, size)| size);
                    writeln!(lines, "{stamp} {size} {relative}").unwrap_or_default();
                    size
                }
                _ => usage(&path),
            };
            let _previous = sizes.insert(path, size);
        }
    }
    let staged = root.join(format!("{SIZES}.new"));
    if let Err(error) = fs::write(&staged, lines).and_then(|()| fs::rename(&staged, &index)) {
        warn(&format!(
            "nested bazel: cannot write {}: {error}",
            index.display()
        ));
    }
    sizes
}

fn usage_without(root: &Path, skipped: &HashSet<PathBuf>) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if skipped.contains(&path) {
                continue;
            }
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => stack.push(path),
                Ok(meta) => total = total.saturating_add(meta.len()),
                Err(_) => {}
            }
        }
    }
    total
}

fn evict(root: &Path, limit: u64, held: &[Held], tag: &str) {
    let trash = root.join(TRASH);
    let repositories = repository_sizes(root);
    let mut skipped: HashSet<PathBuf> = repositories.keys().cloned().collect();
    skipped.extend([
        trash.clone(),
        root.join(crate::OUTPUT_ROOTS),
        root.join(SIZES),
    ]);
    let mut total = repositories
        .values()
        .fold(usage_without(root, &skipped), |sum, &size| {
            sum.saturating_add(size)
        });
    if total <= limit {
        return;
    }
    let install = root.join(crate::INSTALL);
    let mut entries: Vec<(SystemTime, PathBuf)> = entries(root)
        .into_iter()
        .map(|path| (last_used(&path, path.parent() == Some(&install)), path))
        .filter(|&(used, ref path)| !held.iter().any(|lease| lease.holds(path, used)))
        .collect();
    entries.sort();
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
        let size = repositories
            .get(&path)
            .copied()
            .unwrap_or_else(|| usage(&path));
        match move_entry(&path, &trash.join(format!("{tag}-{index}"))) {
            Ok(()) => total = total.saturating_sub(size),
            Err(error) => warn(&format!(
                "nested bazel: cannot evict {}: {error}",
                path.display()
            )),
        }
    }
}

/// Renames `from`, granting the owner write bit Linux needs to reparent a read-only cached repo.
fn move_entry(from: &Path, to: &Path) -> io::Result<()> {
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
    dx_os_sys::fs::make_writable(path);
    if let Err(error) = fs::remove_dir_all(path)
        && error.kind() != ErrorKind::NotFound
    {
        warn(&format!(
            "nested bazel: cannot delete {}: {error}",
            path.display()
        ));
    }
}

fn entries(root: &Path) -> Vec<PathBuf> {
    let mut parents = vec![root.join(crate::INSTALL)];
    parents.extend(dirs(&root.join(crate::REPO_CONTENTS)));
    parents.extend(dirs(
        &root
            .join(crate::REPOSITORY_CACHE)
            .join("content_addressable"),
    ));
    parents.iter().flat_map(|parent| dirs(parent)).collect()
}

fn dirs(parent: &Path) -> Vec<PathBuf> {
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

fn last_used(path: &Path, own: bool) -> SystemTime {
    let now = SystemTime::now();
    let modified = |meta: Metadata| meta.modified().ok().map(|time| time.min(now));
    let itself = || fs::symlink_metadata(path).ok().and_then(modified);
    let newest = if own {
        None
    } else {
        fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.metadata().ok().and_then(modified))
            .max()
    };
    newest.or_else(itself).unwrap_or(SystemTime::UNIX_EPOCH)
}

#[inline]
pub fn warn(message: &str) {
    drop(writeln!(io::stderr().lock(), "{message}"));
}

#[cfg(test)]
mod tests {
    use super::*;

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
        #[cfg(windows)]
        let handle = {
            use std::os::windows::fs::OpenOptionsExt as _;
            const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            File::options()
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(dir)
        };
        #[cfg(not(windows))]
        let handle = File::open(dir);
        handle
            .expect("open dir")
            .set_modified(back(age))
            .expect("dir mtime");
    }

    fn holds(root: &Path, install: &str, bucket: &str) -> Holds {
        let bucket_dir = root.join(bucket);
        Holds {
            downloads: bucket_dir.join("repository-cache"),
            fetched: bucket_dir.join("repo-contents"),
            install: root.join("install").join(install),
            output: root.join("out").join(install),
        }
    }

    fn cached(root: &Path) -> u64 {
        let index = fs::metadata(root.join(SIZES)).map_or(0, |meta| meta.len());
        usage(root) - index
    }

    fn leases(root: &Path) -> usize {
        fs::read_dir(root.join(LEASES)).expect("leases").count()
    }

    #[test]
    fn eviction_drops_the_least_recently_used_entries_and_keeps_the_disk_cache() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let oldest = entry(root, "repo-contents/v2/old", 100, DAY * 3);
        let older = entry(
            root,
            "repository-cache/content_addressable/sha256/d",
            100,
            DAY * 2,
        );
        let fresh = entry(root, "repo-contents/v2/new", 100, Duration::ZERO);
        let install = entry(root, "install/k", 10, Duration::ZERO);
        let disk = entry(root, "disk-cache/ac", 50, DAY * 9);
        assert_eq!(usage(root), 360);
        evict(root, 360, &[], "t");
        assert!(oldest.exists());
        evict(root, 260, &[], "t");
        assert!(!oldest.exists() && older.exists());
        evict(root, 160, &[], "u");
        assert!(!older.exists());
        assert!(fresh.exists() && install.exists() && disk.exists());
        empty_trash(root);
        assert_eq!(cached(root), 160);
    }

    #[cfg(unix)]
    #[test]
    fn eviction_moves_and_deletes_a_read_only_cached_repository() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let repo = entry(root, "repo-contents/v2/ro", 100, DAY);
        let fresh = entry(root, "repo-contents/v2/new", 100, Duration::ZERO);
        fs::create_dir_all(repo.join("sub")).expect("mkdir");
        backdate(&repo.join("sub"), DAY);
        for (path, mode) in [
            (repo.join("f"), 0o444),
            (repo.join("sub"), 0o555),
            (repo.clone(), 0o555),
        ] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
        }
        evict(root, 100, &[], "t");
        assert!(!repo.exists() && fresh.exists());
        empty_trash(root);
        assert_eq!(dirs(&root.join(TRASH)), Vec::<PathBuf>::new());
        assert_eq!(cached(root), 100);
    }

    #[test]
    fn an_unused_install_base_goes_before_recent_repositories_despite_its_future_stamps() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let install = root.join("install/k");
        fs::create_dir_all(&install).expect("mkdir");
        let file = File::create(install.join("f")).expect("create");
        file.set_len(100).expect("size");
        file.set_modified(SystemTime::now() + DAY * 3650)
            .expect("mtime");
        drop(file);
        backdate(&install, DAY * 3);
        let fresh = entry(root, "repo-contents/v2/new", 100, Duration::ZERO);
        evict(root, 100, &[], "t");
        assert!(!install.exists() && fresh.exists());
    }

    #[test]
    fn a_repository_ages_by_its_files_not_its_directory() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let recent = entry(root, "repo-contents/v2/recent", 100, DAY);
        let stale = root.join("repo-contents/v2/stale");
        fs::create_dir_all(&stale).expect("mkdir");
        let file = File::create(stale.join("f")).expect("create");
        file.set_len(100).expect("size");
        file.set_modified(SystemTime::now() - DAY * 3)
            .expect("mtime");
        drop(file);
        evict(root, 100, &[], "t");
        assert!(!stale.exists() && recent.exists());
    }

    #[test]
    fn a_running_lease_keeps_its_install_base_downloads_and_used_repositories() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let install = entry(root, "install/a", 100, DAY * 3);
        let download = entry(
            root,
            "repository-cache/content_addressable/sha256/d",
            100,
            DAY * 3,
        );
        let unused = entry(root, "repo-contents/v2/unused", 100, DAY * 3);
        let other = entry(root, "repo-contents/v2/other", 100, DAY * 2);
        let first = lease(root, u64::MAX, &holds(root, "a", "")).expect("lease");
        let used = entry(root, "repo-contents/v2/used", 100, Duration::ZERO);
        let second = lease(root, 0, &holds(root, "b", "")).expect("second lease");
        assert!(install.exists() && download.exists() && used.exists());
        assert!(!unused.exists() && !other.exists());
        assert_eq!(dirs(&root.join(TRASH)), Vec::<PathBuf>::new());
        assert_eq!(leases(root), 4);
        drop((first, second));
    }

    #[test]
    fn a_lease_whose_test_died_is_removed_and_holds_nothing() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let dead = holds(root, "a", "");
        let install = entry(root, "install/a", 100, Duration::ZERO);
        let download = entry(
            root,
            "repository-cache/content_addressable/sha256/d",
            100,
            Duration::ZERO,
        );
        let used = entry(root, "repo-contents/v2/used", 100, Duration::ZERO);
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
        let _lease = lease(root, 0, &holds(root, "c", "")).expect("lease");
        assert!(!install.exists() && !download.exists() && !used.exists());
        assert_eq!(leases(root), 2);
    }

    #[test]
    fn a_starting_lease_sweeps_output_roots_no_running_test_holds_and_never_evicts_for_them() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let first = lease(root, u64::MAX, &holds(root, "a", "")).expect("lease");
        let live = entry(root, "out/a", 10_000, Duration::ZERO);
        let dead = entry(root, "out/dead", 10_000, Duration::ZERO);
        let repository = entry(root, "repo-contents/v2/r", 10_000, DAY);
        let second = lease(root, 15_000, &holds(root, "b", "")).expect("second lease");
        assert!(live.exists() && !dead.exists() && repository.exists());
        drop((first, second));
    }

    #[test]
    fn a_repository_that_gained_files_since_the_last_lease_is_measured_again() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let grown = entry(root, "repo-contents/v2/grown", 100, DAY * 2);
        let fresh = entry(root, "repo-contents/v2/fresh", 100, Duration::ZERO);
        evict(root, u64::MAX, &[], "t");
        let file = File::create(grown.join("g")).expect("create");
        file.set_len(1000).expect("size");
        file.set_modified(back(DAY)).expect("mtime");
        drop(file);
        backdate(&grown, DAY);
        evict(root, 1000, &[], "u");
        assert!(!grown.exists() && fresh.exists());
    }

    #[test]
    fn an_unreadable_size_index_is_rebuilt() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let old = entry(root, "repo-contents/v2/old", 100, DAY);
        let fresh = entry(root, "repo-contents/v2/fresh", 100, Duration::ZERO);
        fs::write(root.join(SIZES), "x 1 repo-contents/v2/old\n0 y\n\u{fffd}").expect("index");
        evict(root, 150, &[], "t");
        assert!(!old.exists() && fresh.exists());
    }

    #[test]
    fn an_interrupted_eviction_leaves_whole_entries_and_its_trash_is_emptied() {
        let dir = dx_test_scratch::scratch("dx-tools-testing-shared-").expect("scratch");
        let root = dir.path();
        let half = entry(root, "_trash/1-2-0/half", 100, DAY);
        let bazel_trash = entry(root, "repo-contents/v2/_trash/x", 100, DAY * 9);
        let repository = entry(root, "repo-contents/v2/r", 100, DAY);
        assert!(!entries(root).contains(&root.join("repo-contents/v2/_trash")));
        let _lease = lease(root, u64::MAX, &holds(root, "a", "")).expect("lease");
        assert!(!half.exists() && bazel_trash.exists() && repository.exists());
    }
}
