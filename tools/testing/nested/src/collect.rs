use crate::layout::{REPO_CONTENTS, REPOSITORY_CACHE};
use crate::shared::{self, Shares, TRASH};
use dx_os_sys::fs::try_lock_exclusive;
use std::collections::HashSet;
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

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    last_used: SystemTime,
    markers: Vec<PathBuf>,
    path: PathBuf,
    size: u64,
}

pub(crate) fn collect(root: &Path, limit: u64) {
    let shares = Shares::of(limit);
    let trash = root.join(TRASH);
    for collected in [
        trim(
            &root.join(REPO_CONTENTS).join(REPO_LAYOUT),
            shares.repo_contents,
            &trash,
            cached_repos,
            leased_repos,
        ),
        trim(
            &root.join(REPOSITORY_CACHE).join(DOWNLOADS),
            shares.downloads,
            &trash,
            cached_downloads,
            |_| Ok(HashSet::new()),
        ),
    ] {
        if let Err(error) = collected {
            shared::warn(&format!("nested bazel: {error}"));
        }
    }
    shared::empty_trash(root);
}

fn trim(
    cache: &Path,
    share: u64,
    trash: &Path,
    entries: fn(&Path) -> Vec<Entry>,
    in_use: fn(&Path) -> Result<HashSet<PathBuf>, String>,
) -> Result<(), String> {
    if total(&entries(cache)) <= share {
        return Ok(());
    }
    let lock_path = cache.join(GC_LOCK);
    let lock = shared::open(&lock_path)?;
    let locked = try_lock_exclusive(&lock)
        .map_err(|error| format!("cannot lock {}: {error}", lock_path.display()))?;
    if !locked {
        return Ok(());
    }
    let kept = in_use(cache)?;
    fs::create_dir_all(trash)
        .map_err(|error| format!("cannot create {}: {error}", trash.display()))?;
    let tag = format!("{}-{}", shared::epoch_nanos(), process::id());
    for (index, entry) in victims(entries(cache), share, &kept).iter().enumerate() {
        if let Err(error) = discard(entry, &trash.join(format!("{tag}-{index}"))) {
            shared::warn(&format!(
                "nested bazel: cannot collect {}: {error}",
                entry.path.display()
            ));
        }
    }
    drop(lock);
    Ok(())
}

fn total(entries: &[Entry]) -> u64 {
    entries
        .iter()
        .fold(0u64, |sum, entry| sum.saturating_add(entry.size))
}

fn victims(mut entries: Vec<Entry>, share: u64, kept: &HashSet<PathBuf>) -> Vec<Entry> {
    let mut left = total(&entries);
    entries.sort();
    entries.retain(|entry| {
        let goes = left > share && !kept.contains(&entry.path);
        if goes {
            left = left.saturating_sub(entry.size);
        }
        goes
    });
    entries
}

fn discard(entry: &Entry, trash: &Path) -> io::Result<()> {
    for marker in &entry.markers {
        if let Err(error) = fs::remove_file(marker)
            && error.kind() != ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    shared::move_entry(&entry.path, trash)
}

fn cached_repos(cache: &Path) -> Vec<Entry> {
    shared::dirs(cache)
        .iter()
        .flat_map(|inputs| fs::read_dir(inputs).into_iter().flatten().flatten())
        .map(|file| file.path())
        .filter(|file| file.extension().is_some_and(|ext| ext == RECORDED_INPUTS))
        .map(|recorded_inputs| {
            let path = recorded_inputs.with_extension("");
            let recorded_size = path.with_extension(RECORDED_SIZE);
            let size = fs::read_to_string(&recorded_size)
                .ok()
                .and_then(|text| text.trim().parse().ok());
            Entry {
                last_used: shared::last_used(&recorded_inputs),
                size: size.unwrap_or_else(|| shared::usage(&path)),
                markers: vec![recorded_inputs, recorded_size],
                path,
            }
        })
        .collect()
}

fn leased_repos(cache: &Path) -> Result<HashSet<PathBuf>, String> {
    let unreadable =
        |path: &Path, error: &io::Error| format!("cannot read {}: {error}", path.display());
    let leases = cache.join(REPO_LEASES);
    let files = match fs::read_dir(&leases) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(HashSet::new()),
        listed => listed
            .and_then(Iterator::collect::<io::Result<Vec<_>>>)
            .map_err(|error| unreadable(&leases, &error))?,
    };
    let mut repos = HashSet::new();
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
            Ok(text) => repos.extend(text.lines().map(|entry| cache.join(entry))),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(unreadable(&entries, &error)),
        }
    }
    Ok(repos)
}

fn cached_downloads(cache: &Path) -> Vec<Entry> {
    shared::dirs(cache)
        .iter()
        .flat_map(|digest| shared::dirs(digest))
        .filter(|path| path.join(DOWNLOAD).exists())
        .map(|path| Entry {
            last_used: shared::last_used(&path.join(DOWNLOAD)),
            markers: Vec::new(),
            size: shared::usage(&path),
            path,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;

    const LIMIT: u64 = 400;

    fn write(path: &Path, bytes: u64, hours: u64) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let file = File::create(path).expect("create");
        file.set_len(bytes).expect("size");
        let modified = SystemTime::now()
            .checked_sub(Duration::from_hours(hours))
            .expect("past");
        file.set_modified(modified).expect("mtime");
    }

    fn repos(root: &Path) -> PathBuf {
        root.join(REPO_CONTENTS).join(REPO_LAYOUT)
    }

    fn downloads(root: &Path) -> PathBuf {
        root.join(REPOSITORY_CACHE).join(DOWNLOADS)
    }

    fn repo(root: &Path, inputs: &str, bytes: u64, hours: u64) -> PathBuf {
        let path = repos(root).join(inputs).join("id");
        write(&path.join("BUILD.bazel"), bytes, 0);
        write(&path.with_extension(RECORDED_INPUTS), 0, hours);
        path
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
        let measured = repo(root, "b", 1, 3);
        let size = measured.with_extension(RECORDED_SIZE);
        fs::write(&size, "100").expect("size");
        let recorded_inputs = measured.with_extension(RECORDED_INPUTS);
        let repos =
            [("a", 90, 2), ("c", 90, 1)].map(|(name, bytes, hours)| repo(root, name, bytes, hours));
        let downloads = [("a", 20, 2), ("b", 20, 3), ("c", 50, 1)]
            .map(|(name, bytes, hours)| download(root, name, bytes, hours));

        collect(root, LIMIT * 2);
        assert!(measured.exists() && size.exists() && recorded_inputs.exists());
        assert!(downloads.iter().all(|path| path.exists()));

        collect(root, LIMIT);
        assert!(!measured.exists() && !size.exists() && !recorded_inputs.exists());
        assert_eq!(repos.map(|path| path.exists()), [true, true]);
        assert_eq!(downloads.map(|path| path.exists()), [false, false, true]);
        assert_eq!(shared::usage(&root.join(TRASH)), 0);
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
            (Holder::Nobody, ([false, true, true], false)),
            (Holder::DeadLease, ([false, true, true], false)),
            (Holder::LiveLease, ([true, false, true], false)),
            (Holder::UnreadableLease, ([true, true, true], false)),
            (Holder::RepoCommand, ([true, true, true], false)),
            (Holder::DownloadCommand, ([false, true, true], true)),
        ] {
            let dir = dx_test_scratch::tempdir("dx-nested-collect-");
            let root = dir.path();
            let cached =
                [("a", 3), ("b", 2), ("c", 1)].map(|(name, age)| repo(root, name, 100, age));
            let downloaded = download(root, "a", 100, 1);
            let held = holder.hold(root, &cached[0]);
            collect(root, LIMIT);
            assert_eq!(
                (cached.map(|path| path.exists()), downloaded.exists()),
                expected,
                "{holder:?}"
            );
            drop(held);
        }
    }
}
