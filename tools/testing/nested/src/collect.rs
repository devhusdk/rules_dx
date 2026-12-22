use crate::layout::{REPO_CONTENTS, REPOSITORY_CACHE};
use crate::shared::{self, Shares, TRASH};
use core::time::Duration;
use dx_os_sys::fs::{lock_exclusive, try_lock_exclusive};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::fs::{DirEntry, File, Metadata, TryLockError};
use std::io;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process;
use std::time::SystemTime;

pub(crate) const STAMP: &str = ".collected";
const REPO_LAYOUT: &str = "v3";
const REPO_LEASES: &str = "_leases";
const RECORDED_INPUTS: &str = "recorded_inputs";
const RECORDED_SIZE: &str = "size";
const DOWNLOADS: &str = "content_addressable";
const DOWNLOAD: &str = "file";
const GC_LOCK: &str = "gc_lock";
const EXTERNAL: &str = "external";
const INTERVAL: Duration = Duration::from_mins(5);
const RECENT: Duration = Duration::from_hours(3);
const MOST_BYTES: u64 = 1 << 30i32;
const MOST_ENTRIES: usize = 256;
const MOST_LOCKED: usize = 16;

type Names = HashSet<OsString>;

struct Entry {
    last_used: SystemTime,
    path: PathBuf,
    size: u64,
}

impl Entry {
    fn is_in(&self, names: &Names) -> bool {
        self.path
            .file_name()
            .is_some_and(|name| names.contains(name))
    }
}

struct Budget {
    bytes: u64,
    entries: usize,
}

impl Budget {
    const WHOLE: Self = Self {
        bytes: MOST_BYTES,
        entries: MOST_ENTRIES,
    };

    const fn spend(&mut self, size: u64) -> bool {
        let fits = self.entries == Self::WHOLE.entries || (self.entries > 0 && size <= self.bytes);
        if fits {
            self.bytes = self.bytes.saturating_sub(size);
            self.entries = self.entries.saturating_sub(1);
        }
        fits
    }
}

pub(crate) fn collect(root: &Path, limit: u64) {
    let warn = |error: String| shared::warn(&format!("nested bazel: {error}"));
    match start(root, SystemTime::now()) {
        Ok(None) => {}
        Ok(Some(running)) => {
            let shares = Shares::of(limit);
            let trimmed = [
                trim_repos(root, shares.repo_contents),
                trim_downloads(root, shares.downloads),
            ];
            drop(running);
            trimmed.into_iter().filter_map(Result::err).for_each(warn);
        }
        Err(error) => warn(error),
    }
}

fn start(root: &Path, now: SystemTime) -> Result<Option<File>, String> {
    let path = root.join(STAMP);
    let failed = |error: io::Error| format!("cannot stamp {}: {error}", path.display());
    let stamp = shared::open(&path)?;
    match stamp.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(error)) => return Err(failed(error)),
    }
    let last = stamp
        .metadata()
        .and_then(|meta| meta.modified())
        .map_err(failed)?;
    if now.duration_since(last).is_ok_and(|age| age < INTERVAL) {
        return Ok(None);
    }
    stamp.set_modified(now).map_err(failed)?;
    Ok(Some(stamp))
}

fn repos(root: &Path) -> PathBuf {
    root.join(REPO_CONTENTS).join(REPO_LAYOUT)
}

fn downloads(root: &Path) -> PathBuf {
    root.join(REPOSITORY_CACHE).join(DOWNLOADS)
}

fn trim_repos(root: &Path, share: u64) -> Result<(), String> {
    let cache = repos(root);
    let Some(budget) = empty_trash(root, &cache)? else {
        return Ok(());
    };
    let victims = victims(root, cached_repos(&cache), share, budget);
    for batch in victims.chunks(MOST_LOCKED) {
        for garbage in discard_repos(root, &cache, batch)? {
            shared::remove(&garbage);
        }
    }
    Ok(())
}

fn trim_downloads(root: &Path, share: u64) -> Result<(), String> {
    let cache = downloads(root);
    if let Some(budget) = empty_trash(root, &cache)? {
        delete_downloads(&victims(root, cached_downloads(&cache), share, budget));
    }
    Ok(())
}

fn empty_trash(root: &Path, cache: &Path) -> Result<Option<Budget>, String> {
    if !within(root, cache) {
        return Ok(None);
    }
    let trash = cache.join(TRASH);
    fs::create_dir_all(&trash)
        .map_err(|error| format!("cannot create {}: {error}", trash.display()))?;
    if !within(root, &trash) {
        return Ok(None);
    }
    let mut budget = Budget::WHOLE;
    for garbage in shared::dirs(&trash) {
        if !budget.spend(shared::usage(&garbage)) {
            return Ok(None);
        }
        shared::remove(&garbage);
    }
    Ok(Some(budget))
}

fn victims(root: &Path, mut entries: Vec<Entry>, share: u64, mut budget: Budget) -> Vec<Entry> {
    let mut excess = entries
        .iter()
        .fold(0u64, |sum, entry| sum.saturating_add(entry.size))
        .saturating_sub(share);
    if excess == 0 {
        return Vec::new();
    }
    let used = linked_repos(root);
    let now = SystemTime::now();
    entries.retain(|entry| {
        !entry.is_in(&used)
            && now
                .duration_since(entry.last_used)
                .is_ok_and(|age| age >= RECENT)
    });
    entries.sort_by_key(|entry| entry.last_used);
    entries
        .into_iter()
        .take_while(|entry| {
            let goes = excess > 0 && budget.spend(entry.size);
            excess = excess.saturating_sub(entry.size);
            goes
        })
        .collect()
}

fn discard_repos(root: &Path, cache: &Path, batch: &[Entry]) -> Result<Vec<PathBuf>, String> {
    let lock_path = cache.join(GC_LOCK);
    let lock = shared::open(&lock_path)?;
    lock_exclusive(&lock)
        .map_err(|error| format!("cannot lock {}: {error}", lock_path.display()))?;
    let mut used = leased_repos(cache)?;
    used.extend(linked_repos(root));
    let tag = format!("gc-{}-{}", shared::epoch_nanos(), process::id());
    let mut moved = Vec::new();
    for (index, entry) in batch
        .iter()
        .filter(|entry| {
            !entry.is_in(&used)
                && shared::last_used(&entry.path.with_extension(RECORDED_INPUTS)) == entry.last_used
        })
        .enumerate()
    {
        let garbage = cache.join(TRASH).join(format!("{tag}-{index}"));
        if let Err(error) = move_repo(&entry.path, &garbage) {
            warn_kept(&entry.path, &error);
        }
        moved.push(garbage);
    }
    drop(lock);
    Ok(moved)
}

fn move_repo(repo: &Path, garbage: &Path) -> io::Result<()> {
    shared::move_entry(repo, garbage)?;
    for extension in [RECORDED_INPUTS, RECORDED_SIZE] {
        delete_file(&repo.with_extension(extension))?;
    }
    Ok(())
}

fn delete_downloads(victims: &[Entry]) {
    for entry in victims {
        if shared::last_used(&entry.path) == entry.last_used
            && let Err(error) = delete_file(&entry.path)
        {
            warn_kept(&entry.path, &error);
        }
    }
}

fn delete_file(path: &Path) -> io::Result<()> {
    fs::remove_file(path).or_else(|error| match error.kind() {
        ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    })
}

fn warn_kept(path: &Path, error: &io::Error) {
    shared::warn(&format!(
        "nested bazel: cannot collect {}: {error}",
        path.display()
    ));
}

fn within(root: &Path, dir: &Path) -> bool {
    dir.ancestors()
        .take_while(|ancestor| *ancestor != root)
        .all(is_dir)
}

fn is_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

fn cached_repos(cache: &Path) -> Vec<Entry> {
    shared::dirs(cache)
        .iter()
        .flat_map(|inputs| fs::read_dir(inputs).into_iter().flatten().flatten())
        .map(|file| file.path())
        .filter(|file| file.extension().is_some_and(|ext| ext == RECORDED_INPUTS))
        .map(|record| (record.with_extension(""), record))
        .filter(|(path, _)| is_dir(path))
        .map(|(path, record)| {
            let size = fs::read_to_string(path.with_extension(RECORDED_SIZE))
                .ok()
                .and_then(|text| text.trim().parse().ok());
            Entry {
                last_used: shared::last_used(&record),
                size: size.unwrap_or_else(|| shared::usage(&path)),
                path,
            }
        })
        .collect()
}

fn leased_repos(cache: &Path) -> Result<Names, String> {
    let unreadable =
        |path: &Path, error: &io::Error| format!("cannot read {}: {error}", path.display());
    let leases = cache.join(REPO_LEASES);
    let files = match fs::read_dir(&leases) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Names::new()),
        listed => listed
            .and_then(Iterator::collect::<io::Result<Vec<_>>>)
            .map_err(|error| unreadable(&leases, &error))?,
    };
    let mut repos = Names::new();
    for path in files.iter().map(DirEntry::path) {
        if path.extension().is_none_or(|ext| ext != "lock") {
            continue;
        }
        let ended = File::options()
            .write(true)
            .open(&path)
            .and_then(|lock| try_lock_exclusive(&lock));
        if matches!(ended, Ok(true)) {
            continue;
        }
        let entries = path.with_extension("entries");
        match fs::read_to_string(&entries) {
            Ok(text) => repos.extend(
                text.lines()
                    .filter_map(|entry| Path::new(entry).file_name())
                    .map(OsStr::to_owned),
            ),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(unreadable(&entries, &error)),
        }
    }
    Ok(repos)
}

fn linked_repos(root: &Path) -> Names {
    shared::outputs(root)
        .iter()
        .flat_map(|output| shared::dirs(output))
        .flat_map(|base| {
            fs::read_dir(base.join(EXTERNAL))
                .into_iter()
                .flatten()
                .flatten()
        })
        .filter_map(|repo| fs::read_link(repo.path()).ok())
        .filter_map(|target| target.file_name().map(OsStr::to_owned))
        .collect()
}

fn cached_downloads(cache: &Path) -> Vec<Entry> {
    shared::dirs(cache)
        .iter()
        .flat_map(|digests| shared::dirs(digests))
        .map(|digest| digest.join(DOWNLOAD))
        .filter_map(|path| {
            let meta = fs::symlink_metadata(&path).ok().filter(Metadata::is_file)?;
            Some(Entry {
                last_used: shared::last_used(&path),
                size: meta.len(),
                path,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_os_sys::fs::link_dir;
    use std::thread;

    const LIMIT: u64 = 400;

    fn age(path: &Path, hours: u64) {
        let modified = SystemTime::now()
            .checked_sub(Duration::from_hours(hours))
            .expect("past");
        dx_test_scratch::set_modified(path, modified).expect("mtime");
    }

    fn write(path: &Path, bytes: u64, hours: u64) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        File::create(path)
            .and_then(|file| file.set_len(bytes))
            .expect("write");
        age(path, hours);
    }

    fn collect_when_due(root: &Path, limit: u64) {
        write(&root.join(STAMP), 0, 1);
        collect(root, limit);
    }

    fn repo(root: &Path, id: &str, bytes: u64, hours: u64) -> PathBuf {
        let path = repos(root).join(id).join(id);
        write(&path.join("BUILD.bazel"), bytes, 0);
        write(&path.with_extension(RECORDED_INPUTS), 0, hours);
        path
    }

    fn measured_repo(root: &Path, id: &str, size: u64, hours: u64) -> PathBuf {
        let path = repo(root, id, 1, hours);
        fs::write(path.with_extension(RECORDED_SIZE), size.to_string()).expect("size");
        path
    }

    fn all_victims(root: &Path, entries: Vec<Entry>) -> Vec<Entry> {
        victims(root, entries, 0, Budget::WHOLE)
    }

    fn files(repo: &Path) -> [bool; 3] {
        [
            repo.join("BUILD.bazel"),
            repo.with_extension(RECORDED_INPUTS),
            repo.with_extension(RECORDED_SIZE),
        ]
        .map(|file| file.exists())
    }

    fn download(root: &Path, digest: &str, bytes: u64, hours: u64) -> PathBuf {
        let path = downloads(root).join("sha256").join(digest).join(DOWNLOAD);
        write(&path, bytes, hours);
        path
    }

    fn locked(path: &Path) -> File {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let file = shared::open(path).expect("lock file");
        assert!(try_lock_exclusive(&file).expect("lock"));
        file
    }

    #[test]
    fn the_least_recently_used_entries_go_until_each_cache_is_within_its_share() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let measured = measured_repo(root, "b", 100, 6);
        let repos_left =
            [("a", 90, 5), ("c", 90, 4)].map(|(id, bytes, hours)| repo(root, id, bytes, hours));
        let downloaded = [("a", 20, 5), ("b", 20, 6), ("c", 50, 4)]
            .map(|(digest, bytes, hours)| download(root, digest, bytes, hours));

        collect_when_due(root, LIMIT * 2);
        assert_eq!(files(&measured), [true; 3]);
        assert!(downloaded.iter().all(|path| path.exists()));

        collect_when_due(root, LIMIT);
        assert_eq!(files(&measured), [false; 3]);
        assert_eq!(repos_left.map(|path| path.exists()), [true, true]);
        assert_eq!(
            downloaded.each_ref().map(|path| path.exists()),
            [false, false, true]
        );
        assert!(
            downloaded
                .iter()
                .filter_map(|path| path.parent())
                .all(is_dir)
        );
        assert_eq!(shared::usage(&repos(root).join(TRASH)), 0);
    }

    #[test]
    fn entries_used_within_three_hours_stay_over_the_share() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cached = [2, 4].map(|hours| {
            let name = hours.to_string();
            [repo(root, &name, 1, hours), download(root, &name, 1, hours)]
        });
        collect_when_due(root, 0);
        assert_eq!(
            cached.map(|paths| paths.map(|path| path.exists())),
            [[true; 2], [false; 2]]
        );
    }

    #[test]
    fn a_test_that_ends_deletes_a_bounded_part_of_the_excess() {
        for (sizes, left) in [
            (vec![1; MOST_ENTRIES + 2], 2),
            (vec![MOST_BYTES / 2, MOST_BYTES / 2, 1], 1),
            (vec![MOST_BYTES + 1, 1, 1], 2),
        ] {
            let dir = dx_test_scratch::tempdir("dx-nested-collect-");
            let root = dir.path();
            let newest_first: Vec<PathBuf> = sizes
                .iter()
                .rev()
                .zip(4u64..)
                .map(|(size, hours)| measured_repo(root, &hours.to_string(), *size, hours))
                .collect();
            for expected in [left, 0] {
                collect_when_due(root, 0);
                let kept: Vec<bool> = newest_first.iter().map(|path| path.exists()).collect();
                let newest: Vec<bool> = (0..sizes.len()).map(|index| index < expected).collect();
                assert_eq!(kept, newest);
            }
        }
    }

    #[test]
    fn trash_that_a_killed_collection_left_goes_first_and_within_the_same_bound() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let trashes = [repos(root), downloads(root)].map(|cache| cache.join(TRASH));
        for trash in &trashes {
            write(&trash.join("staged"), 0, 0);
            for index in 0..MOST_ENTRIES + 2 {
                write(&trash.join(index.to_string()).join("f"), 1, 0);
            }
        }
        let cached = [repo(root, "a", 1, 4), download(root, "a", 1, 4)];
        for (left, kept) in [(2, true), (0, false)] {
            collect_when_due(root, 0);
            for trash in &trashes {
                assert_eq!(shared::dirs(trash).len(), left);
                assert!(trash.join("staged").exists());
            }
            assert_eq!(cached.each_ref().map(|path| path.exists()), [kept; 2]);
        }
    }

    #[test]
    fn a_collection_starts_once_in_an_interval_and_only_while_no_other_runs() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let last = SystemTime::UNIX_EPOCH + Duration::from_hours(24);
        let stamp = root.join(STAMP);
        write(&stamp, 0, 0);
        dx_test_scratch::set_modified(&stamp, last).expect("mtime");
        let start_after = |elapsed: Duration| start(root, last + elapsed).expect("stamp");
        assert!(start_after(Duration::from_mins(4)).is_none());
        let running = start_after(INTERVAL);
        assert!(running.is_some());
        assert!(start_after(INTERVAL * 2).is_none());
        drop(running);
        assert!(start_after(INTERVAL).is_none());
        assert!(start_after(INTERVAL * 2).is_some());
    }

    #[derive(Debug, Clone, Copy)]
    enum Holder {
        DeadLease,
        DownloadCommand,
        LiveLease,
        Nobody,
        UnreadableLease,
    }

    impl Holder {
        fn hold(self, root: &Path, repo: &Path) -> Option<File> {
            let lease = repos(root).join(REPO_LEASES).join("id.lock");
            let entries = lease.with_extension("entries");
            let entry = repo.strip_prefix(repos(root)).expect("entry");
            match self {
                Self::Nobody => None,
                Self::DownloadCommand => Some(locked(&downloads(root).join(GC_LOCK))),
                Self::DeadLease | Self::LiveLease => {
                    let lock = locked(&lease);
                    fs::write(&entries, format!("{}\n", entry.display())).expect("entries");
                    matches!(self, Self::LiveLease).then_some(lock)
                }
                Self::UnreadableLease => {
                    let lock = locked(&lease);
                    fs::create_dir_all(&entries).expect("entries");
                    Some(lock)
                }
            }
        }
    }

    #[test]
    fn repositories_that_a_running_command_leases_stay() {
        for (holder, expected) in [
            (Holder::Nobody, [false, false]),
            (Holder::DeadLease, [false, false]),
            (Holder::LiveLease, [true, false]),
            (Holder::UnreadableLease, [true, true]),
            (Holder::DownloadCommand, [false, false]),
        ] {
            let dir = dx_test_scratch::tempdir("dx-nested-collect-");
            let root = dir.path();
            let cached = ["a", "b"].map(|id| repo(root, id, 1, 4));
            let downloaded = download(root, "a", 1, 4);
            let held = holder.hold(root, &cached[0]);
            collect_when_due(root, 0);
            assert_eq!(cached.map(|path| path.exists()), expected, "{holder:?}");
            assert!(!downloaded.exists(), "{holder:?}");
            drop(held);
        }
    }

    #[test]
    fn a_collection_waits_for_a_command_that_holds_the_lock() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cached = repo(root, "a", 1, 4);
        let held = locked(&repos(root).join(GC_LOCK));
        thread::scope(|scope| {
            let _collection = scope.spawn(|| collect_when_due(root, 0));
            assert!(cached.exists());
            drop(held);
        });
        assert!(!cached.exists());
    }

    #[test]
    fn a_repository_that_a_running_test_links_to_stays() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cached = ["linked", "unused"].map(|id| repo(root, id, 1, 4));
        let output = root.join("out/test");
        let lease = shared::lease(
            root,
            u64::MAX,
            &shared::Holds {
                downloads: root.join(REPOSITORY_CACHE),
                fetched: root.join(REPO_CONTENTS),
                install: root.join("install/bazel"),
                output: output.clone(),
            },
        )
        .expect("lease");
        let external = output.join("base").join(EXTERNAL);
        fs::create_dir_all(&external).expect("mkdir");
        link_dir(&cached[0], &external.join("repo")).expect("link");
        collect_when_due(root, 0);
        assert_eq!(cached.each_ref().map(|path| path.exists()), [true, false]);
        fs::remove_dir_all(&output).expect("the test ends");
        collect_when_due(root, 0);
        assert!(!cached[0].exists());
        drop(lease);
    }

    #[test]
    fn an_entry_used_after_the_listing_stays() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cache = repos(root);
        let cached = ["leased", "touched", "unused"].map(|id| repo(root, id, 1, 5));
        let downloaded = ["touched", "unused"].map(|digest| download(root, digest, 1, 5));
        let listed = all_victims(root, cached_repos(&cache));
        let listed_downloads = all_victims(root, cached_downloads(&downloads(root)));
        assert_eq!((listed.len(), listed_downloads.len()), (3, 2));
        let held = Holder::LiveLease.hold(root, &cached[0]);
        age(&cached[1].with_extension(RECORDED_INPUTS), 4);
        age(&downloaded[0], 4);
        fs::create_dir_all(cache.join(TRASH)).expect("trash");
        let moved = discard_repos(root, &cache, &listed).expect("discard");
        assert_eq!(moved.len(), 1);
        assert_eq!(cached.map(|path| path.exists()), [true, true, false]);
        delete_downloads(&listed_downloads);
        assert_eq!(downloaded.map(|path| path.exists()), [true, false]);
        drop(held);
    }

    #[test]
    fn a_failed_rename_leaves_the_entry_whole() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cache = repos(root);
        let cached = measured_repo(root, "a", 1, 4);
        let listed = all_victims(root, cached_repos(&cache));
        for kept in [true, false] {
            let moved = discard_repos(root, &cache, &listed).expect("discard");
            assert_eq!(moved.len(), 1);
            assert_eq!(files(&cached), [kept; 3]);
            fs::create_dir_all(cache.join(TRASH)).expect("trash");
        }
    }

    #[test]
    fn nothing_behind_a_link_is_collected() {
        for (rel, trash_stays) in [
            ("repo-contents", true),
            ("repo-contents/v3", true),
            ("repo-contents/v3/a", false),
            ("repo-contents/v3/a/a", false),
            ("repo-contents/v3/_trash", true),
        ] {
            let dir = dx_test_scratch::tempdir("dx-nested-collect-");
            let root = dir.path().join("root");
            let cached = measured_repo(&root, "a", 1, 4);
            let garbage = repos(&root).join(TRASH).join("gc-a");
            fs::create_dir_all(&garbage).expect("trash");
            let outside = dir.path().join("outside");
            fs::rename(root.join(rel), &outside).expect("move");
            link_dir(&outside, &root.join(rel)).expect("link");
            collect_when_due(&root, 0);
            assert_eq!(files(&cached), [true; 3], "{rel}");
            assert_eq!(garbage.exists(), trash_stays, "{rel}");
        }
    }
}
