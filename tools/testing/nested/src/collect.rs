use crate::layout::{REPO_CONTENTS, REPOSITORY_CACHE};
use crate::shared::{self, Shares, TRASH};
use core::iter;
use core::time::Duration;
use dx_os_sys::fs::try_lock_exclusive;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::fs::{DirEntry, File};
use std::io;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process;
use std::time::SystemTime;

const REPO_LAYOUT: &str = "v3";
const REPO_LEASES: &str = "_leases";
const RECORDED_INPUTS: &str = "recorded_inputs";
const RECORDED_SIZE: &str = "size";
const DOWNLOADS: &str = "content_addressable";
const DOWNLOAD: &str = "file";
const GC_LOCK: &str = "gc_lock";
const EXTERNAL: &str = "external";
const RECENT: Duration = Duration::from_hours(3);
const MOST_BYTES: u64 = 1 << 30i32;
const MOST_ENTRIES: usize = 256;
const MOST_LOCKED: usize = 16;

type Names = HashSet<OsString>;

struct Entry {
    last_used: SystemTime,
    path: PathBuf,
    record: PathBuf,
    recorded_size: Option<PathBuf>,
    size: u64,
}

impl Entry {
    fn is_in(&self, names: &Names) -> bool {
        self.path
            .file_name()
            .is_some_and(|name| names.contains(name))
    }

    fn move_to(&self, garbage: &Path) -> io::Result<()> {
        shared::move_entry(&self.path, garbage)?;
        for file in iter::once(&self.record).chain(&self.recorded_size) {
            if let Err(error) = fs::remove_file(file)
                && error.kind() != ErrorKind::NotFound
            {
                return Err(error);
            }
        }
        Ok(())
    }
}

struct Cache<'a> {
    dir: PathBuf,
    entries: fn(&Path) -> Vec<Entry>,
    leased: fn(&Path) -> Result<Names, String>,
    root: &'a Path,
    share: u64,
}

impl<'a> Cache<'a> {
    fn repos(root: &'a Path, share: u64) -> Self {
        Self {
            dir: root.join(REPO_CONTENTS).join(REPO_LAYOUT),
            entries: cached_repos,
            leased: leased_repos,
            root,
            share,
        }
    }

    fn downloads(root: &'a Path, share: u64) -> Self {
        Self {
            dir: root.join(REPOSITORY_CACHE).join(DOWNLOADS),
            entries: cached_downloads,
            leased: |_| Ok(Names::new()),
            root,
            share,
        }
    }

    fn trim(&self) -> Result<(), String> {
        if !within(self.root, &self.dir) {
            return Ok(());
        }
        let victims = self.victims();
        if victims.is_empty() {
            return Ok(());
        }
        let trash = self.dir.join(TRASH);
        fs::create_dir_all(&trash)
            .map_err(|error| format!("cannot create {}: {error}", trash.display()))?;
        if !within(self.root, &trash) {
            return Ok(());
        }
        for batch in victims.chunks(MOST_LOCKED) {
            for garbage in self.discard(batch, &trash)? {
                shared::remove(&garbage);
            }
        }
        Ok(())
    }

    fn victims(&self) -> Vec<Entry> {
        let mut entries = (self.entries)(&self.dir);
        let mut excess = entries
            .iter()
            .fold(0u64, |sum, entry| sum.saturating_add(entry.size))
            .saturating_sub(self.share);
        if excess == 0 {
            return Vec::new();
        }
        let used = linked_repos(self.root);
        let now = SystemTime::now();
        entries.retain(|entry| {
            !entry.is_in(&used)
                && now
                    .duration_since(entry.last_used)
                    .is_ok_and(|age| age >= RECENT)
        });
        entries.sort_by_key(|entry| entry.last_used);
        let mut room = entries
            .first()
            .map_or(0, |oldest| oldest.size.max(MOST_BYTES));
        entries
            .into_iter()
            .take(MOST_ENTRIES)
            .take_while(|entry| {
                let goes = excess > 0 && entry.size <= room;
                excess = excess.saturating_sub(entry.size);
                room = room.saturating_sub(entry.size);
                goes
            })
            .collect()
    }

    fn discard(&self, batch: &[Entry], trash: &Path) -> Result<Vec<PathBuf>, String> {
        let lock_path = self.dir.join(GC_LOCK);
        let lock = shared::open(&lock_path)?;
        let locked = try_lock_exclusive(&lock)
            .map_err(|error| format!("cannot lock {}: {error}", lock_path.display()))?;
        if !locked {
            return Ok(Vec::new());
        }
        let mut used = (self.leased)(&self.dir)?;
        used.extend(linked_repos(self.root));
        let tag = format!("gc-{}-{}", shared::epoch_nanos(), process::id());
        let mut moved = Vec::new();
        for (index, entry) in batch
            .iter()
            .filter(|entry| {
                !entry.is_in(&used) && shared::last_used(&entry.record) == entry.last_used
            })
            .enumerate()
        {
            let garbage = trash.join(format!("{tag}-{index}"));
            if let Err(error) = entry.move_to(&garbage) {
                shared::warn(&format!(
                    "nested bazel: cannot collect {}: {error}",
                    entry.path.display()
                ));
            }
            moved.push(garbage);
        }
        drop(lock);
        Ok(moved)
    }
}

pub(crate) fn collect(root: &Path, limit: u64) {
    let shares = Shares::of(limit);
    for cache in [
        Cache::repos(root, shares.repo_contents),
        Cache::downloads(root, shares.downloads),
    ] {
        if let Err(error) = cache.trim() {
            shared::warn(&format!("nested bazel: {error}"));
        }
    }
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
            let recorded_size = path.with_extension(RECORDED_SIZE);
            let size = fs::read_to_string(&recorded_size)
                .ok()
                .and_then(|text| text.trim().parse().ok());
            Entry {
                last_used: shared::last_used(&record),
                size: size.unwrap_or_else(|| shared::usage(&path)),
                path,
                record,
                recorded_size: Some(recorded_size),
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
        .flat_map(|digest| shared::dirs(digest))
        .map(|path| (path.join(DOWNLOAD), path))
        .filter(|(record, _)| fs::symlink_metadata(record).is_ok_and(|meta| meta.is_file()))
        .map(|(record, path)| Entry {
            last_used: shared::last_used(&record),
            size: shared::usage(&path),
            path,
            record,
            recorded_size: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_os_sys::fs::link_dir;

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

    fn repos(root: &Path) -> PathBuf {
        Cache::repos(root, 0).dir
    }

    fn downloads(root: &Path) -> PathBuf {
        Cache::downloads(root, 0).dir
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

    fn files(repo: &Path) -> [bool; 3] {
        [
            repo.join("BUILD.bazel"),
            repo.with_extension(RECORDED_INPUTS),
            repo.with_extension(RECORDED_SIZE),
        ]
        .map(|file| file.exists())
    }

    fn download(root: &Path, digest: &str, bytes: u64, hours: u64) -> PathBuf {
        let path = downloads(root).join("sha256").join(digest);
        write(&path.join(DOWNLOAD), bytes, hours);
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

        collect(root, LIMIT * 2);
        assert_eq!(files(&measured), [true; 3]);
        assert!(downloaded.iter().all(|path| path.exists()));

        collect(root, LIMIT);
        assert_eq!(files(&measured), [false; 3]);
        assert_eq!(repos_left.map(|path| path.exists()), [true, true]);
        assert_eq!(downloaded.map(|path| path.exists()), [false, false, true]);
        for cache in [repos(root), downloads(root)] {
            assert_eq!(shared::usage(&cache.join(TRASH)), 0);
        }
    }

    #[test]
    fn entries_used_within_three_hours_stay_over_the_share() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cached = [2, 4].map(|hours| {
            let name = hours.to_string();
            [repo(root, &name, 1, hours), download(root, &name, 1, hours)]
        });
        collect(root, 0);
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
                collect(root, 0);
                let kept: Vec<bool> = newest_first.iter().map(|path| path.exists()).collect();
                let newest: Vec<bool> = (0..sizes.len()).map(|index| index < expected).collect();
                assert_eq!(kept, newest);
            }
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum Holder {
        DeadLease,
        DownloadCommand,
        LiveLease,
        Nobody,
        RepoCommand,
        UnreadableLease,
    }

    impl Holder {
        fn hold(self, root: &Path, repo: &Path) -> Option<File> {
            let lease = repos(root).join(REPO_LEASES).join("id.lock");
            let entries = lease.with_extension("entries");
            let entry = repo.strip_prefix(repos(root)).expect("entry");
            match self {
                Self::Nobody => None,
                Self::RepoCommand => Some(locked(&repos(root).join(GC_LOCK))),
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
    fn entries_that_a_running_command_uses_stay() {
        for (holder, expected) in [
            (Holder::Nobody, ([false, false], false)),
            (Holder::DeadLease, ([false, false], false)),
            (Holder::LiveLease, ([true, false], false)),
            (Holder::UnreadableLease, ([true, true], false)),
            (Holder::RepoCommand, ([true, true], false)),
            (Holder::DownloadCommand, ([false, false], true)),
        ] {
            let dir = dx_test_scratch::tempdir("dx-nested-collect-");
            let root = dir.path();
            let cached = ["a", "b"].map(|id| repo(root, id, 1, 4));
            let downloaded = download(root, "a", 1, 4);
            let held = holder.hold(root, &cached[0]);
            collect(root, 0);
            assert_eq!(
                (cached.map(|path| path.exists()), downloaded.exists()),
                expected,
                "{holder:?}"
            );
            drop(held);
        }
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
        collect(root, 0);
        assert_eq!(cached.each_ref().map(|path| path.exists()), [true, false]);
        fs::remove_dir_all(&output).expect("the test ends");
        collect(root, 0);
        assert!(!cached[0].exists());
        drop(lease);
    }

    #[test]
    fn an_entry_used_after_the_listing_stays() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cached = ["leased", "touched", "unused"].map(|id| repo(root, id, 1, 5));
        let cache = Cache::repos(root, 0);
        let listed = cache.victims();
        assert_eq!(listed.len(), cached.len());
        let held = Holder::LiveLease.hold(root, &cached[0]);
        age(&cached[1].with_extension(RECORDED_INPUTS), 4);
        let trash = cache.dir.join(TRASH);
        fs::create_dir_all(&trash).expect("trash");
        assert_eq!(cache.discard(&listed, &trash).expect("discard").len(), 1);
        assert_eq!(cached.map(|path| path.exists()), [true, true, false]);
        drop(held);
    }

    #[test]
    fn a_failed_rename_leaves_the_entry_whole() {
        let dir = dx_test_scratch::tempdir("dx-nested-collect-");
        let root = dir.path();
        let cached = measured_repo(root, "a", 1, 4);
        let cache = Cache::repos(root, 0);
        let listed = cache.victims();
        let trash = root.join("trash");
        assert_eq!(cache.discard(&listed, &trash).expect("discard").len(), 1);
        assert_eq!(files(&cached), [true; 3]);
        fs::create_dir_all(&trash).expect("trash");
        assert_eq!(cache.discard(&listed, &trash).expect("discard").len(), 1);
        assert_eq!(files(&cached), [false; 3]);
    }

    #[test]
    fn nothing_behind_a_link_is_collected() {
        for rel in [
            "repo-contents",
            "repo-contents/v3",
            "repo-contents/v3/a",
            "repo-contents/v3/a/a",
            "repo-contents/v3/_trash",
        ] {
            let dir = dx_test_scratch::tempdir("dx-nested-collect-");
            let root = dir.path().join("root");
            let cached = measured_repo(&root, "a", 1, 4);
            fs::create_dir_all(repos(&root).join(TRASH)).expect("trash");
            let outside = dir.path().join("outside");
            fs::rename(root.join(rel), &outside).expect("move");
            link_dir(&outside, &root.join(rel)).expect("link");
            collect(&root, 0);
            assert_eq!(files(&cached), [true; 3], "{rel}");
        }
    }
}
