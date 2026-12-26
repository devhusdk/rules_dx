use super::AdoptError;
use alloc::collections::BTreeSet;
use core::time::Duration;
use dx_error::stdio;
use dx_module_bazel::IgnoredDirs;
use dx_path::host::Os;
use dx_path::state;
use notify::{Config, ErrorKind, PollWatcher, RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{Config as DebounceConfig, DebounceEventResult, DebouncedEventBatch};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const fn plans_watches(os: Os) -> bool {
    matches!(os, Os::Linux)
}

const POLLED_FILESYSTEMS: &[&str] = &["9p", "drvfs", "fuse.drvfs", "nfs", "nfs4", "cifs", "smb3"];

const fn replays_earlier_changes(os: Os) -> bool {
    matches!(os, Os::Macos)
}

const fn filters_directory_touches(os: Os) -> bool {
    matches!(os, Os::Windows)
}

pub const WATCHABLE_COMMANDS: &[&str] = &[
    "build",
    "test",
    "run",
    "lint",
    "typecheck",
    "format",
    "check",
];

pub const WATCH_DEBOUNCE_MS: u64 = 200;

const WATCH_POLL_INTERVAL: Duration = Duration::from_secs(1);

const WATCH_ROOT_CHECK: Duration = Duration::from_millis(500);

const WATCH_SETTLE: Duration = Duration::from_millis(2 * WATCH_DEBOUNCE_MS);

const WATCH_SETTLE_CAP: Duration = Duration::from_millis(10 * WATCH_DEBOUNCE_MS);

const WATCH_START_GRACE: Duration = Duration::from_secs(2);

const WATCH_START_MARKER: &str = ".dx-watch-start-";

#[derive(Debug)]
enum Backend {
    Native(RecommendedWatcher),
    Poll(PollWatcher),
}

#[derive(Debug)]
pub struct ChangeWatcher(Backend);

#[derive(Debug)]
pub struct WatchSession {
    ignored: IgnoredDirs,
    canonical_root: PathBuf,
    events: Receiver<DebounceEventResult>,
    polling: bool,
    reports: Vec<PathBuf>,
    root: PathBuf,
    watches: Mutex<Watches>,
}

#[derive(Debug)]
struct Watches {
    debouncer: notify_debouncer_mini::Debouncer<ChangeWatcher>,
    shallow: BTreeSet<PathBuf>,
    unwatched: BTreeSet<PathBuf>,
}

impl notify::Watcher for ChangeWatcher {
    #[inline]
    fn configure(&mut self, option: Config) -> notify::Result<bool> {
        match self.0 {
            Backend::Native(ref mut watcher) => watcher.configure(option),
            Backend::Poll(ref mut watcher) => watcher.configure(option),
        }
    }

    #[inline]
    fn kind() -> notify::WatcherKind {
        RecommendedWatcher::kind()
    }

    #[inline]
    fn new<F>(mut event_handler: F, config: Config) -> notify::Result<Self>
    where
        F: notify::EventHandler,
    {
        let polled = config.poll_interval() == Some(WATCH_POLL_INTERVAL);
        let mut live = polled || !replays_earlier_changes(Os::host());
        let created = Instant::now();
        let filtered = move |event: notify::Result<notify::Event>| {
            if let Ok(ref found) = event
                && !live
            {
                let marker = is_start_marker(found);
                live = marker || created.elapsed() >= WATCH_START_GRACE;
                if !live || marker {
                    return;
                }
            }
            let relevant = match event {
                Ok(ref changed) => {
                    is_change(&changed.kind)
                        && !(filters_directory_touches(Os::host()) && is_directory_touch(changed))
                }
                Err(_) => true,
            };
            if relevant {
                event_handler.handle_event(event);
            }
        };
        if polled {
            PollWatcher::new(filtered, config).map(|watcher| Self(Backend::Poll(watcher)))
        } else {
            RecommendedWatcher::new(filtered, config).map(|watcher| Self(Backend::Native(watcher)))
        }
    }

    #[inline]
    fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        match self.0 {
            Backend::Native(ref mut watcher) => watcher.unwatch(path),
            Backend::Poll(ref mut watcher) => watcher.unwatch(path),
        }
    }

    #[inline]
    fn watch(&mut self, path: &Path, recursive_mode: RecursiveMode) -> notify::Result<()> {
        match self.0 {
            Backend::Native(ref mut watcher) => watcher.watch(path, recursive_mode),
            Backend::Poll(ref mut watcher) => watcher.watch(path, recursive_mode),
        }
    }
}

impl Watches {
    fn add(&mut self, root: &Path, dir: &Path, ignored: &IgnoredDirs) -> notify::Result<()> {
        let mut plan = Vec::new();
        if plans_watches(Os::host()) {
            let _pruned = plan_watches(root, dir, ignored, &mut plan);
        } else {
            plan.push((dir.to_path_buf(), RecursiveMode::Recursive));
        }
        for (path, mode) in plan {
            self.debouncer.watcher().watch(&path, mode)?;
            if mode == RecursiveMode::NonRecursive {
                let _inserted = self.shallow.insert(path);
            }
        }
        Ok(())
    }
}

impl WatchSession {
    fn check_root(&self) -> Result<(), AdoptError> {
        if self.root.is_dir() {
            Ok(())
        } else {
            Err(AdoptError::WatchFailed {
                detail: format!("watch root removed: {}", self.root.display()),
            })
        }
    }

    fn coalesce(&self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut kept = coalesce_watch_paths(&[&self.root, &self.canonical_root], paths);
        kept.retain(|path| !self.ignores(path));
        kept
    }

    #[inline]
    pub fn drain(&self) -> Result<Vec<PathBuf>, AdoptError> {
        let mut paths = Vec::new();
        for batch in self.events.try_iter() {
            paths.extend(self.receive(batch)?);
        }
        Ok(self.coalesce(paths))
    }

    fn ignores(&self, path: &Path) -> bool {
        let Some(rel) = path
            .strip_prefix(&self.root)
            .or_else(|_| path.strip_prefix(&self.canonical_root))
            .ok()
        else {
            return false;
        };
        let name = dx_path::posix(rel);
        let ignored = if path.is_file() {
            self.ignored.ignores_file(&name)
        } else {
            self.ignored.ignores(&name)
        };
        ignored
            || self
                .reports
                .iter()
                .any(|report| rel == report || dx_atomic_fs::is_staging_sibling(report, rel))
    }

    #[must_use]
    #[inline]
    pub const fn polling(&self) -> bool {
        self.polling
    }

    fn receive(&self, batch: DebounceEventResult) -> Result<Vec<PathBuf>, AdoptError> {
        let mut watches = self.watches.lock().unwrap_or_else(PoisonError::into_inner);
        let paths = batch_paths(&self.root, batch, &mut watches.unwatched, &mut io::stderr())?;
        for path in &paths {
            let Ok(relative) = path.strip_prefix(&self.root) else {
                continue;
            };
            let fresh = path
                .parent()
                .is_some_and(|parent| watches.shallow.contains(parent))
                && fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
                && !is_ignored_dir(relative, &self.ignored);
            if !fresh {
                continue;
            }
            if let Err(error) = watches.add(&self.root, path, &self.ignored)
                && matches!(error.kind, ErrorKind::MaxFilesWatch)
            {
                return Err(AdoptError::WatchFailed {
                    detail: watch_error(&error),
                });
            }
        }
        Ok(paths)
    }

    #[inline]
    pub fn start(
        watch_root: &Path,
        reports: &[PathBuf],
        force_poll: bool,
    ) -> Result<Self, AdoptError> {
        Self::start_with(watch_root, reports, force_poll || should_poll(watch_root))
    }

    fn start_with(watch_root: &Path, reports: &[PathBuf], poll: bool) -> Result<Self, AdoptError> {
        let (tx, events) = channel();
        let mut notify_config = Config::default().with_follow_symlinks(false);
        if poll {
            stdio::eprint_line(format_args!(
                "watching by polling every {}s",
                WATCH_POLL_INTERVAL.as_secs()
            ));
            notify_config = notify_config.with_poll_interval(WATCH_POLL_INTERVAL);
        }
        let config = DebounceConfig::default()
            .with_timeout(Duration::from_millis(WATCH_DEBOUNCE_MS))
            .with_notify_config(notify_config);
        let debouncer = notify_debouncer_mini::new_debouncer_opt::<_, ChangeWatcher>(config, tx)
            .map_err(|error| AdoptError::WatchSpawn {
                detail: watch_error(&error),
            })?;
        let ignored = IgnoredDirs::read(watch_root)
            .map_err(|error| AdoptError::path_io(watch_root, &error))?;
        let mut watches = Watches {
            debouncer,
            shallow: BTreeSet::new(),
            unwatched: BTreeSet::new(),
        };
        watches
            .add(watch_root, watch_root, &ignored)
            .map_err(|error| AdoptError::WatchSpawn {
                detail: watch_error(&error),
            })?;
        if replays_earlier_changes(Os::host()) && !poll {
            let marker = watch_root.join(format!(
                "{WATCH_START_MARKER}{}-{}",
                process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |since| since.as_nanos())
            ));
            if File::create(&marker).is_ok() {
                dx_atomic_fs::discard_file(&marker);
            }
        }
        let canonical_root = watch_root
            .canonicalize()
            .unwrap_or_else(|_| watch_root.to_path_buf());
        let relative_reports = reports
            .iter()
            .filter_map(|report| {
                report
                    .strip_prefix(watch_root)
                    .or_else(|_| report.strip_prefix(&canonical_root))
                    .ok()
                    .map(Path::to_path_buf)
            })
            .collect();
        Ok(Self {
            ignored,
            canonical_root,
            events,
            polling: poll,
            reports: relative_reports,
            root: watch_root.to_path_buf(),
            watches: Mutex::new(watches),
        })
    }

    #[inline]
    pub fn wait(&self, timeout: Duration) -> Result<Vec<PathBuf>, AdoptError> {
        self.wait_on(timeout, |limit| self.events.recv_timeout(limit))
    }

    fn wait_on(
        &self,
        timeout: Duration,
        mut receive: impl FnMut(Duration) -> Result<DebounceEventResult, RecvTimeoutError>,
    ) -> Result<Vec<PathBuf>, AdoptError> {
        let deadline = from_now(timeout);
        let mut paths = loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let received = receive(left.min(WATCH_ROOT_CHECK));
            self.check_root()?;
            let coalesced = match received {
                Ok(batch) => self.coalesce(self.receive(batch)?),
                Err(RecvTimeoutError::Timeout) => Vec::new(),
                Err(error) => {
                    return Err(AdoptError::WatchFailed {
                        detail: error.to_string(),
                    });
                }
            };
            if !coalesced.is_empty() {
                break coalesced;
            }
            if Instant::now() >= deadline {
                return Ok(coalesced);
            }
        };
        let cap = from_now(WATCH_SETTLE_CAP);
        let mut quiet = from_now(WATCH_SETTLE);
        loop {
            let left = quiet.min(cap).saturating_duration_since(Instant::now());
            match receive(left) {
                Ok(batch) => {
                    let more = self.coalesce(self.receive(batch)?);
                    if !more.is_empty() {
                        quiet = from_now(WATCH_SETTLE);
                        paths.extend(more);
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(error) => {
                    return Err(AdoptError::WatchFailed {
                        detail: error.to_string(),
                    });
                }
            }
        }
        self.check_root()?;
        Ok(self.coalesce(paths))
    }
}

fn batch_paths(
    root: &Path,
    batch: DebounceEventResult,
    unwatched: &mut BTreeSet<PathBuf>,
    notes: &mut dyn io::Write,
) -> Result<Vec<PathBuf>, AdoptError> {
    match batch {
        Ok(DebouncedEventBatch::Events(events)) => {
            Ok(events.into_iter().map(|event| event.path).collect())
        }
        // Why: any other batch means that changes were missed, so the whole root counts as changed.
        Ok(_) => Ok(vec![root.to_path_buf()]),
        Err(error) if skips_an_entry(root, &error) => {
            let known = unwatched.len();
            unwatched.extend(error.paths.iter().cloned());
            // Why: polling meets the same unreadable entry again on every poll.
            if unwatched.len() > known {
                drop(stdio::write_line(
                    notes,
                    format_args!("not watched: {error}"),
                ));
            }
            Ok(Vec::new())
        }
        Err(error) => Err(AdoptError::WatchFailed {
            detail: watch_error(&error),
        }),
    }
}

#[must_use]
#[inline]
pub fn coalesce_watch_paths(roots: &[&Path], mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.retain(|path| {
        roots
            .iter()
            .any(|root| path.strip_prefix(root).is_ok_and(should_watch_path))
    });
    paths.sort();
    paths.dedup();
    paths
}

#[must_use]
#[inline]
pub const fn is_change(kind: &notify::EventKind) -> bool {
    use notify::event::{AccessKind, AccessMode, EventKind};
    match *kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write))
        | EventKind::Any
        | EventKind::Create(_)
        | EventKind::Modify(_)
        | EventKind::Remove(_)
        | EventKind::Other => true,
        EventKind::Access(_) => false,
    }
}

#[must_use]
#[inline]
pub fn is_directory_touch(event: &notify::Event) -> bool {
    use notify::event::{EventKind, ModifyKind};
    matches!(event.kind, EventKind::Modify(ModifyKind::Any))
        && !event.paths.is_empty()
        && event.paths.iter().all(|path| path.is_dir())
}

fn from_now(duration: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(duration).unwrap_or(now)
}

fn is_ignored_dir(relative: &Path, ignored: &IgnoredDirs) -> bool {
    !should_watch_path(relative) || ignored.ignores(&dx_path::posix(relative))
}

fn is_start_marker(event: &notify::Event) -> bool {
    event.paths.iter().any(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(WATCH_START_MARKER))
    })
}

#[must_use]
#[inline]
pub fn mountinfo_needs_polling(mountinfo: &str, root: &Path) -> bool {
    mountinfo
        .lines()
        .filter_map(|line| {
            let (before, after) = line.split_once(" - ")?;
            let mount_point = unescape_mount_point(before.split(' ').nth(4)?);
            let fs_type = after.split(' ').next()?;
            root.starts_with(&mount_point)
                .then_some((mount_point.len(), fs_type))
        })
        .max_by_key(|&(depth, _)| depth)
        .is_some_and(|(_, fs_type)| POLLED_FILESYSTEMS.contains(&fs_type))
}

#[inline]
pub fn plan_watch(command: &str, ci: bool) -> Result<String, AdoptError> {
    if ci {
        return Err(AdoptError::WatchRefusesCi);
    }
    if !WATCHABLE_COMMANDS.contains(&command) {
        return Err(AdoptError::NotWatchable {
            command: command.to_owned(),
        });
    }
    Ok(format!("watch:{command}:debounce={WATCH_DEBOUNCE_MS}ms"))
}

fn plan_watches(
    root: &Path,
    dir: &Path,
    ignored: &IgnoredDirs,
    plan: &mut Vec<(PathBuf, RecursiveMode)>,
) -> bool {
    let start = plan.len();
    let mut pruned = false;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let child = entry.path();
            let skipped = child
                .strip_prefix(root)
                .is_ok_and(|relative| is_ignored_dir(relative, ignored));
            pruned |= skipped || plan_watches(root, &child, ignored, plan);
        }
    }
    if pruned {
        plan.push((dir.to_path_buf(), RecursiveMode::NonRecursive));
    } else {
        plan.truncate(start);
        plan.push((dir.to_path_buf(), RecursiveMode::Recursive));
    }
    pruned
}

const fn polls_mounts(os: Os) -> bool {
    matches!(os, Os::Linux)
}

fn should_poll(root: &Path) -> bool {
    if !polls_mounts(Os::host()) {
        return false;
    }
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    fs::read_to_string("/proc/self/mountinfo")
        .is_ok_and(|mountinfo| mountinfo_needs_polling(&mountinfo, &canonical))
}

#[must_use]
#[inline]
pub fn should_watch_path(relative: &Path) -> bool {
    let names: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    let root_ignored = names.first().is_some_and(|name| name.starts_with("bazel-"))
        || state::is_rendered(relative)
        || relative.starts_with(state::LOCAL_DIR);
    let probe = names.last().is_some_and(|name| {
        let lowered = name.to_lowercase();
        lowered.starts_with(".dx-case-probe-") || lowered.starts_with(WATCH_START_MARKER)
    });
    !root_ignored && !probe && !names.iter().any(|name| name == ".git")
}

// Why: notify names the entry it could not watch and goes on with the others, but an error that ends a watch names the root or nothing.
fn skips_an_entry(root: &Path, error: &notify::Error) -> bool {
    !matches!(error.kind, ErrorKind::MaxFilesWatch)
        && !error.paths.is_empty()
        && error.paths.iter().all(|path| path != root)
}

fn unescape_mount_point(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut rest = field;
    while let Some((head, tail)) = rest.split_once('\\') {
        out.push_str(head);
        let code = tail
            .get(..3)
            .filter(|digits| digits.bytes().all(|digit| matches!(digit, b'0'..=b'7')))
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if let (Some(byte), Some(after)) = (code, tail.get(3..)) {
            out.push(char::from(byte));
            rest = after;
        } else {
            out.push('\\');
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

fn watch_error(error: &notify::Error) -> String {
    if matches!(error.kind, ErrorKind::MaxFilesWatch) {
        format!(
            "{error}; raise fs.inotify.max_user_watches, for example \
             `sudo sysctl fs.inotify.max_user_watches=524288`"
        )
    } else {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_os_sys_core::fs::link_dir;
    use notify::{Error, Event};
    use notify_debouncer_mini::{DebouncedEvent, DebouncedEventKind};
    use std::thread;

    #[test]
    fn each_os_arm_of_the_watch_policy() {
        for (os, plans, replays, touches, polls) in [
            (Os::Linux, true, false, false, true),
            (Os::Macos, false, true, false, false),
            (Os::Windows, false, false, true, false),
        ] {
            assert_eq!(plans_watches(os), plans, "plans: {os:?}");
            assert_eq!(replays_earlier_changes(os), replays, "replays: {os:?}");
            assert_eq!(filters_directory_touches(os), touches, "touches: {os:?}");
            assert_eq!(polls_mounts(os), polls, "polls: {os:?}");
        }
    }

    #[test]
    fn mountinfo_picks_polled_filesystems() {
        let mountinfo = "\
20 1 8:1 / / rw - ext4 /dev/sda1 rw
31 20 0:27 / /mnt/c rw,noatime - 9p C:\\134 rw,aname=drvfs
32 20 0:28 / /mnt/nfs rw - nfs4 srv:/x rw
33 31 0:29 / /mnt/c/native rw - ext4 /dev/sdb rw
";
        let needs = |path: &str| mountinfo_needs_polling(mountinfo, Path::new(path));
        assert!(needs("/mnt/c/Users/me/ws"));
        assert!(needs("/mnt/nfs/ws"));
        assert!(!needs("/home/me/ws"));
        assert!(!needs("/mnt/c/native/ws"));
        assert!(!needs("/mnt/cc/ws"));
    }

    #[test]
    fn mountinfo_unescapes_mount_points() {
        let mountinfo = "\
20 1 8:1 / / rw - ext4 /dev/sda1 rw
32 20 0:28 / /mnt/my\\040share rw - nfs4 srv:/x rw
";
        assert!(mountinfo_needs_polling(
            mountinfo,
            Path::new("/mnt/my share/ws")
        ));
        assert!(!mountinfo_needs_polling(
            mountinfo,
            Path::new("/mnt/my\\040share/ws")
        ));
    }

    #[test]
    fn only_a_plain_modify_of_directories_is_a_touch() {
        use notify::event::{CreateKind, DataChange, EventKind, ModifyKind};
        let scratch = dx_test_scratch::tempdir("dx-watch-touch-");
        let dir = scratch.path().to_path_buf();
        let file = dir.join("main.rs");
        fs::write(&file, "fn main() {}").expect("source");
        let event = |kind, path: &Path| Event::new(kind).add_path(path.to_path_buf());
        let modify = EventKind::Modify(ModifyKind::Any);
        assert!(is_directory_touch(&event(modify, &dir)));
        assert!(!is_directory_touch(&event(modify, &file)));
        assert!(!is_directory_touch(&Event::new(modify)));
        assert!(!is_directory_touch(&event(
            EventKind::Create(CreateKind::Folder),
            &dir
        )));
        assert!(!is_directory_touch(&event(
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            &dir
        )));
    }

    #[test]
    fn plan_skips_symlinks_and_ignored_dirs() {
        use notify::RecursiveMode::{NonRecursive, Recursive};
        let scratch = dx_test_scratch::tempdir("dx-watch-plan-");
        let root = scratch.path().join("ws");
        let outside = scratch.path().join("output_base");
        fs::create_dir_all(outside.join("k8-fastbuild/bin")).expect("output base");
        for dir in [
            "src/lib",
            "vendor/big",
            "node/.git/objects",
            ".git/objects",
            "docs",
        ] {
            fs::create_dir_all(root.join(dir)).expect("tree");
        }
        link_dir(&outside, &root.join("bazel-out")).expect("bazel-out link");
        link_dir(&root.join("src"), &root.join("docs/src")).expect("docs link");
        fs::write(
            root.join("REPO.bazel"),
            "ignore_directories([\"vendor\"])\n",
        )
        .expect("REPO.bazel");
        let ignored = IgnoredDirs::read(&root).expect("reads");
        let mut plan = Vec::new();
        assert!(plan_watches(&root, &root, &ignored, &mut plan));
        plan.sort_by(|item, right| item.0.cmp(&right.0));
        assert_eq!(
            plan,
            vec![
                (root.clone(), NonRecursive),
                (root.join("docs"), Recursive),
                (root.join("node"), NonRecursive),
                (root.join("src"), Recursive),
            ]
        );
    }

    #[test]
    fn polling_session_observes_an_edit() {
        let scratch = dx_test_scratch::tempdir("dx-watch-poll-");
        let root = scratch.path().to_path_buf();
        let session = WatchSession::start_with(&root, &[], true).expect("session starts");
        fs::write(root.join("polled.txt"), "edit").expect("write");
        drop(wait_for(&session, "polled.txt"));
    }

    #[cfg(target_os = "linux")]
    fn raw_until(session: &WatchSession, name: &str) -> Vec<PathBuf> {
        let deadline = from_now(dx_test_wait::time_left());
        let mut seen = Vec::new();
        loop {
            let now = Instant::now();
            assert!(now < deadline, "sentinel {name} never arrived: {seen:?}");
            if let Ok(batch) = session
                .events
                .recv_timeout(deadline.saturating_duration_since(now))
            {
                seen.extend(session.receive(batch).expect("batch"));
            }
            if seen.iter().any(|path| path.ends_with(name)) {
                return seen;
            }
        }
    }

    #[test]
    fn reads_never_count_as_changes() {
        use notify::event::{
            AccessKind, AccessMode, CreateKind, EventKind, MetadataKind, ModifyKind, RemoveKind,
            RenameMode,
        };
        for kind in [
            EventKind::Access(AccessKind::Open(AccessMode::Any)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Access(AccessKind::Read),
        ] {
            assert!(!is_change(&kind), "{kind:?}");
        }
        for kind in [
            EventKind::Access(AccessKind::Close(AccessMode::Write)),
            EventKind::Create(CreateKind::File),
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
            EventKind::Remove(RemoveKind::File),
        ] {
            assert!(is_change(&kind), "{kind:?}");
        }
    }

    #[test]
    fn running_out_of_inotify_watches_names_the_sysctl() {
        let error = Error::new(ErrorKind::MaxFilesWatch);
        assert!(
            watch_error(&error).contains("fs.inotify.max_user_watches"),
            "{}",
            watch_error(&error)
        );
        assert_eq!(
            watch_error(&Error::path_not_found()),
            Error::path_not_found().to_string()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn session_adds_no_watches_under_a_bazel_out_symlink_or_ignored_dir() {
        let scratch = dx_test_scratch::tempdir("dx-watch-symlink-");
        let root = scratch.path().join("ws");
        let outside = scratch.path().join("output_base");
        fs::create_dir_all(outside.join("bin")).expect("output base");
        fs::create_dir_all(root.join("vendor/pkg")).expect("ignored dir");
        fs::create_dir_all(root.join(".git")).expect("git dir");
        fs::create_dir_all(root.join("src")).expect("source dir");
        fs::write(
            root.join("REPO.bazel"),
            "ignore_directories([\"vendor*\"])\n",
        )
        .expect("REPO.bazel");
        link_dir(&outside, &root.join("bazel-out")).expect("bazel-out link");
        let session = WatchSession::start_with(&root, &[], false).expect("session starts");
        fs::write(outside.join("bin/out.o"), "built").expect("output write");
        fs::write(root.join("vendor/pkg/a.rs"), "vendored").expect("vendor write");
        fs::write(root.join(".git/index"), "index").expect("git write");
        fs::create_dir_all(root.join("src/new")).expect("new dir");
        fs::create_dir_all(root.join("fresh")).expect("fresh dir");
        let mut seen = raw_until(&session, "fresh");
        fs::write(root.join("fresh/b.rs"), "b").expect("write in fresh dir");
        fs::write(root.join("src/new/a.rs"), "a").expect("write in new dir");
        seen.extend(raw_until(&session, "a.rs"));
        assert!(
            seen.iter().any(|path| path.ends_with("fresh/b.rs")),
            "a directory created at a shallow-watched root is watched: {seen:?}"
        );
        assert!(
            !seen.iter().any(|path| path.starts_with(&outside)
                || path.starts_with(root.join("bazel-out"))
                || path.starts_with(root.join("vendor"))
                || path.starts_with(root.join(".git"))),
            "no watch may sit under a symlink or an ignored dir: {seen:?}"
        );
    }

    #[test]
    fn session_coalesce_drops_ignored_paths() {
        let scratch = dx_test_scratch::tempdir("dx-watch-coalesce-ignore-");
        let root = scratch.path().join("ws");
        fs::create_dir_all(root.join("vendor/pkg")).expect("ignored dir");
        fs::write(
            root.join("REPO.bazel"),
            "ignore_directories([\"vendor\"])\n",
        )
        .expect("REPO.bazel");
        let session = WatchSession::start_with(&root, &[], false).expect("session starts");
        let canonical = root.canonicalize().expect("canonical root");
        let trigger = session.coalesce(vec![
            root.join("vendor/pkg/a.rs"),
            canonical.join("vendor/pkg/b.rs"),
            root.join("vendor"),
            root.join("vendored/a.rs"),
            root.join("src/main.rs"),
        ]);
        assert_eq!(
            trigger,
            vec![root.join("src/main.rs"), root.join("vendored/a.rs")]
        );
    }

    #[test]
    fn missed_changes_count_as_a_change_of_the_root() {
        let scratch = dx_test_scratch::tempdir("dx-watch-missed-");
        let mut session = WatchSession::start(scratch.path(), &[], false).expect("session starts");
        let (batches, events) = channel();
        session.events = events;
        batches
            .send(Ok(DebouncedEventBatch::Rescan))
            .expect("rescan batch");
        let trigger = session.wait(dx_test_wait::time_left()).expect("wait");
        assert_eq!(trigger, [scratch.path().to_path_buf()]);
    }

    #[test]
    fn only_an_error_about_one_entry_keeps_the_session() {
        let root = Path::new("/ws");
        let denied = || Error::io(io::ErrorKind::PermissionDenied.into());
        let entry = root.join("private");
        assert!(skips_an_entry(root, &denied().add_path(entry.clone())));
        assert!(!skips_an_entry(
            root,
            &denied().add_path(root.to_path_buf())
        ));
        assert!(!skips_an_entry(root, &denied()));
        assert!(!skips_an_entry(
            root,
            &Error::new(ErrorKind::MaxFilesWatch).add_path(entry)
        ));
    }

    #[test]
    fn an_entry_that_cannot_be_watched_is_named_once() {
        let root = Path::new("/ws");
        let mut unwatched = BTreeSet::new();
        let mut notes = Vec::new();
        for entry in ["private", "private", "secret", "private"] {
            let denied = Error::io(io::ErrorKind::PermissionDenied.into());
            let batch = Err(denied.add_path(root.join(entry)));
            let paths = batch_paths(root, batch, &mut unwatched, &mut notes).expect("skipped");
            assert_eq!(paths, Vec::<PathBuf>::new());
        }
        let notes = String::from_utf8(notes).expect("text");
        let named: Vec<bool> = notes.lines().map(|line| line.contains("private")).collect();
        assert_eq!(named, [true, false], "{notes}");
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_directory_does_not_end_the_session() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::tempdir("dx-watch-unreadable-");
        let private = scratch.path().join("private");
        fs::create_dir_all(&private).expect("private directory");
        let allow = |mode| {
            fs::set_permissions(&private, fs::Permissions::from_mode(mode)).expect("permissions");
        };
        allow(0o000);
        let session = WatchSession::start(scratch.path(), &[], false).expect("session starts");
        fs::write(scratch.path().join("sentinel.txt"), "x").expect("write");
        let seen = wait_for(&session, "sentinel.txt");
        allow(0o755);
        assert!(!seen.is_empty(), "the readable part is still watched");
    }

    #[test]
    fn session_fails_once_its_root_is_removed() {
        for (force_poll, silent) in [(false, false), (false, true), (true, false)] {
            let case = format!("polling {force_poll}, no event {silent}");
            let scratch = dx_test_scratch::tempdir("dx-watch-root-gone-");
            let root = scratch.path().join("ws");
            fs::create_dir_all(&root).expect("watch root");
            let session = WatchSession::start(&root, &[], force_poll).expect("session starts");
            fs::remove_dir_all(&root).expect("remove root");
            let mut received = false;
            let error = session
                .wait_on(Duration::from_secs(3600), |limit| {
                    assert!(
                        limit <= WATCH_ROOT_CHECK,
                        "{case}: the wait blocks for {limit:?} without a check of its root"
                    );
                    assert!(
                        !received,
                        "{case}: the wait goes on after its root is removed"
                    );
                    received = true;
                    if silent {
                        Err(RecvTimeoutError::Timeout)
                    } else {
                        session.events.recv_timeout(limit)
                    }
                })
                .expect_err("a removed root is an observer failure");
            assert!(
                matches!(&error, AdoptError::WatchFailed { detail } if detail.contains("watch root removed")),
                "{case}: {error:?}"
            );
        }
    }

    #[test]
    fn session_ignores_generated_outputs() {
        let scratch = dx_test_scratch::tempdir("dx-watch-ignored-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("bazel-bin")).expect("generated dir");
        fs::create_dir_all(root.join(".cache/dx")).expect("state dir");
        let session = WatchSession::start(&root, &[], false).expect("session starts");
        fs::write(root.join("bazel-bin/output.rs"), "generated").expect("generated write");
        fs::write(root.join(".cache/dx/current"), "state").expect("state write");
        fs::write(root.join("sentinel.txt"), "done").expect("sentinel");
        let seen = wait_for(&session, "sentinel.txt");
        assert!(
            !seen.iter().any(|path| path
                .strip_prefix(&root)
                .expect("under the root")
                .components()
                .any(|part| part.as_os_str() == "bazel-bin" || part.as_os_str() == ".cache")),
            "generated outputs must never trigger a rerun: {seen:?}"
        );
    }

    #[test]
    fn session_ignores_reads_of_watched_files() {
        let scratch = dx_test_scratch::tempdir("dx-watch-reads-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("src")).expect("source dir");
        fs::write(root.join("src/main.rs"), "fn main() {}").expect("source");
        drop(fs::read(root.join("src/main.rs")).expect("warm read"));
        let _: usize = fs::read_dir(root.join("src")).expect("warm list").count();
        let session = WatchSession::start(&root, &[], false).expect("session starts");
        fs::write(root.join("warm.txt"), "warm").expect("warm");
        drop(wait_for(&session, "warm.txt"));
        drop(fs::read(root.join("src/main.rs")).expect("read"));
        let _: usize = fs::read_dir(root.join("src")).expect("list").count();
        fs::write(root.join("sentinel.txt"), "done").expect("sentinel");
        let changes = wait_for(&session, "sentinel.txt");
        assert!(
            !changes
                .iter()
                .any(|path| path.components().any(|part| part.as_os_str() == "src")),
            "reading is not a change: {changes:?}"
        );
    }

    #[test]
    fn session_ignores_report_files_and_their_staging_siblings() {
        let scratch = dx_test_scratch::tempdir("dx-watch-reports-");
        let root = scratch.path().to_path_buf();
        let reports = [root.join("out.sarif"), root.join("reports/lint.sarif")];
        fs::create_dir_all(root.join("reports")).expect("reports dir");
        let session = WatchSession::start(&root, &reports, false).expect("session starts");
        for report in &reports {
            dx_atomic_fs::write_atomic(report, b"report").expect("write report");
        }
        fs::write(root.join("src.txt"), "edit").expect("write src");
        let trigger = wait_for(&session, "src.txt");
        for report in &reports {
            let rel = report.strip_prefix(&root).expect("report under root");
            let name = Path::new(rel.file_name().expect("report name"));
            assert!(
                !trigger.iter().any(|path| path.ends_with(rel)
                    || path
                        .file_name()
                        .is_some_and(|file| dx_atomic_fs::is_staging_sibling(
                            name,
                            Path::new(file)
                        ))),
                "{trigger:?}"
            );
        }
        assert!(
            trigger.iter().any(|path| path.ends_with("src.txt")),
            "{trigger:?}"
        );
    }

    #[test]
    fn session_ignores_reports_only_by_workspace_relative_path() {
        let scratch = dx_test_scratch::tempdir("dx-watch-reports-rel-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("sub")).expect("mkdir");
        let session =
            WatchSession::start(&root, &[root.join("out.sarif")], false).expect("session starts");
        fs::write(root.join("sub/out.sarif"), "x").expect("write");
        drop(wait_for(&session, "sub/out.sarif"));
        drop(session.drain().expect("drain"));
        fs::write(root.join(".tmpabc"), "x").expect("write");
        drop(wait_for(&session, ".tmpabc"));
    }

    #[test]
    fn session_ignores_writes_under_ignored_dirs() {
        let scratch = dx_test_scratch::tempdir("dx-watch-session-ignore-");
        let root = scratch.path().join("ws");
        fs::create_dir_all(root.join("vendor/pkg")).expect("ignored dir");
        fs::write(
            root.join("REPO.bazel"),
            "ignore_directories([\"vendor*\"])\n",
        )
        .expect("REPO.bazel");
        let session = WatchSession::start_with(&root, &[], false).expect("session starts");
        fs::write(root.join("vendor/pkg/a.rs"), "vendored").expect("vendor write");
        fs::write(root.join("sentinel.txt"), "done").expect("sentinel");
        let seen = wait_for(&session, "sentinel.txt");
        assert!(
            !seen.iter().any(|path| path
                .strip_prefix(&root)
                .or_else(|_| path.strip_prefix(&session.canonical_root))
                .is_ok_and(|rel| rel.starts_with("vendor"))),
            "a write under an ignored dir must never trigger a rerun: {seen:?}"
        );
    }

    #[test]
    fn session_merges_a_burst_split_across_debounce_batches() {
        let scratch = dx_test_scratch::tempdir("dx-watch-split-");
        let root = scratch.path().to_path_buf();
        let mut session = WatchSession::start(&root, &[], false).expect("session starts");
        let (batches, events) = channel();
        session.events = events;
        let batch = |name: &str| -> DebounceEventResult {
            let path = root.join(name);
            fs::write(&path, name).expect("write");
            Ok(DebouncedEventBatch::Events(vec![DebouncedEvent::new(
                path,
                DebouncedEventKind::Any,
            )]))
        };
        batches.send(batch("a.txt")).expect("first batch");
        batches.send(batch("b.txt")).expect("second batch");
        let trigger = session.wait(dx_test_wait::time_left()).expect("wait");
        for name in ["a.txt", "b.txt"] {
            assert!(
                trigger.iter().any(|path| path.ends_with(name)),
                "{name} must be in the one trigger: {trigger:?}"
            );
        }
        batches.send(batch("sentinel.txt")).expect("sentinel batch");
        let rest = wait_for(&session, "sentinel.txt");
        for name in ["a.txt", "b.txt"] {
            assert!(
                !rest.iter().any(|path| path.ends_with(name)),
                "the split burst is one trigger: {rest:?}"
            );
        }
    }

    #[test]
    fn session_observes_writes_made_while_it_lives() {
        let scratch = dx_test_scratch::tempdir("dx-watch-session-");
        let root = scratch.path().to_path_buf();
        let session = WatchSession::start(&root, &[], false).expect("session starts");
        let writer = root;
        thread::spawn(move || {
            fs::write(writer.join("during.txt"), "edit").expect("write during.txt");
        })
        .join()
        .expect("writer");
        drop(wait_for(&session, "during.txt"));
    }

    #[test]
    fn session_reports_created_files_and_times_out_when_idle() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-watch-");
        let root = scratch.path().to_path_buf();
        let session = WatchSession::start(&root, &[], false).expect("session starts");
        fs::write(root.join("trigger.txt"), "change").expect("write trigger");
        drop(wait_for(&session, "trigger.txt"));
        drop(session);
        let idle = WatchSession::start(&root, &[], false)
            .expect("idle session starts")
            .wait(Duration::from_millis(300))
            .expect("watch idle");
        assert!(idle.is_empty(), "idle watch must time out empty: {idle:?}");
    }

    #[test]
    fn session_reports_rename_delete_and_config_changes() {
        let scratch = dx_test_scratch::tempdir("dx-watch-mutations-");
        let root = scratch.path().to_path_buf();
        fs::write(root.join("before.txt"), "renamed").expect("seed file");
        fs::write(root.join("gone.txt"), "deleted").expect("seed file");
        let session = WatchSession::start(&root, &[], false).expect("session starts");
        fs::rename(root.join("before.txt"), root.join("after.txt")).expect("rename");
        drop(wait_for(&session, "after.txt"));
        fs::remove_file(root.join("gone.txt")).expect("delete");
        drop(wait_for(&session, "gone.txt"));
        fs::write(root.join("BUILD.bazel"), "# config").expect("config edit");
        drop(wait_for(&session, "BUILD.bazel"));
    }

    #[test]
    fn session_start_on_a_missing_root_fails() {
        let scratch = dx_test_scratch::tempdir("dx-watch-missing-");
        let missing = scratch.path().join("missing");
        assert!(
            matches!(
                WatchSession::start(&missing, &[], false),
                Err(AdoptError::WatchSpawn { .. })
            ),
            "a missing watch root must fail to start"
        );
    }

    #[test]
    fn session_watches_a_root_under_a_bazel_named_parent() {
        let scratch = dx_test_scratch::tempdir("dx-watch-bazel-parent-");
        let root = scratch.path().join("bazel-x").join("ws");
        fs::create_dir_all(root.join("src")).expect("source dir");
        fs::create_dir_all(root.join(".git")).expect("git dir");
        let session = WatchSession::start(&root, &[], false).expect("session starts");
        fs::write(root.join(".git/index"), "index").expect("git write");
        fs::write(root.join("src/a.rs"), "fn a() {}").expect("source write");
        let trigger = wait_for(&session, "a.rs");
        assert!(
            trigger.iter().any(|path| path.ends_with("src/a.rs")),
            "source edit under a bazel-named parent must be reported: {trigger:?}"
        );
        assert!(
            !trigger.iter().any(|path| path.ends_with(".git/index")),
            "{trigger:?}"
        );
    }

    fn wait_for(session: &WatchSession, name: &str) -> Vec<PathBuf> {
        let deadline = from_now(dx_test_wait::time_left());
        let mut seen = Vec::new();
        loop {
            let now = Instant::now();
            assert!(now < deadline, "sentinel {name} never arrived: {seen:?}");
            let batch = session
                .wait(deadline.saturating_duration_since(now))
                .expect("wait");
            seen.extend(batch);
            if seen.iter().any(|path| path.ends_with(name)) {
                return seen;
            }
        }
    }

    #[test]
    fn watch_coalesce_drops_ignored_paths() {
        let trigger = coalesce_watch_paths(
            &[Path::new("/tmp/ws")],
            vec![
                PathBuf::from("/tmp/ws/bazel-bin/a.rs"),
                PathBuf::from("/tmp/ws/.cache/dx/current"),
                PathBuf::from("/tmp/ws/.git/index"),
                PathBuf::from("/tmp/ws/src/main.rs"),
            ],
        );
        assert_eq!(trigger, vec![PathBuf::from("/tmp/ws/src/main.rs")]);
    }

    #[test]
    fn watch_coalesces_bursts_into_a_single_trigger() {
        let first = PathBuf::from("/tmp/ws/src/main.rs");
        let second = PathBuf::from("/tmp/ws/src/lib.rs");
        let trigger = coalesce_watch_paths(
            &[Path::new("/tmp/ws")],
            vec![first.clone(), first.clone(), second.clone(), first.clone()],
        );
        assert_eq!(trigger, vec![second, first]);
    }

    #[test]
    fn watch_execution_gaps_matrix_is_wont_fix() {
        for watchable in [
            "build",
            "test",
            "run",
            "lint",
            "typecheck",
            "format",
            "check",
        ] {
            assert!(
                plan_watch(watchable, false).is_ok(),
                "{watchable} must stay watchable"
            );
            assert!(
                plan_watch(watchable, true).is_err(),
                "{watchable} must still refuse CI"
            );
        }
        for not_watchable in [
            "audit",
            "bazel",
            "clean",
            "completion",
            "coverage",
            "deploy",
            "docs",
            "sync",
            "generate",
            "init",
            "status",
            "update",
            "watch",
        ] {
            let err = plan_watch(not_watchable, false).expect_err("not watchable");
            assert_eq!(
                err,
                AdoptError::NotWatchable {
                    command: not_watchable.to_owned(),
                },
                "{not_watchable} must stay not watchable"
            );
        }
        assert_eq!(WATCH_DEBOUNCE_MS, 200);
    }

    #[test]
    fn watch_freeze_holds() {
        assert_eq!(
            plan_watch("test", false).expect("plan"),
            format!("watch:test:debounce={WATCH_DEBOUNCE_MS}ms")
        );
        drop(plan_watch("docs", false).unwrap_err());
        drop(plan_watch("test", true).unwrap_err());
    }

    #[test]
    fn watch_ignores_case_probe_files() {
        assert!(!should_watch_path(Path::new("src/.dx-case-probe-1-0")));
        assert!(!should_watch_path(Path::new(".DX-CASE-PROBE-1-0")));
        assert!(!should_watch_path(Path::new(".dx-watch-start-1-0")));
    }

    #[test]
    fn watch_ignores_frozen_outputs_and_overlays() {
        assert!(!should_watch_path(Path::new("bazel-bin/a.rs")));
        assert!(!should_watch_path(Path::new(
            "bazel-out/k8-fastbuild/bin/a.rs"
        )));
        assert!(!should_watch_path(Path::new(".cache/dx/current")));
        assert!(!should_watch_path(Path::new(".cache/dx/bin/dx")));
        assert!(!should_watch_path(Path::new(".git/index")));
        assert!(!should_watch_path(Path::new(".git/refs/heads/main")));
        assert!(should_watch_path(Path::new("")));
        assert!(should_watch_path(Path::new("src/main.rs")));
        assert!(should_watch_path(Path::new("BUILD.bazel")));
        assert!(should_watch_path(Path::new(".github/workflows/ci.yml")));
    }

    #[test]
    fn watch_keeps_changes_under_a_bazel_named_parent() {
        let root = Path::new("/tmp/bazel-x/ws");
        let trigger = coalesce_watch_paths(
            &[root],
            vec![
                PathBuf::from("/tmp/bazel-x/ws/src/a.rs"),
                PathBuf::from("/tmp/bazel-x/ws/.git/index"),
                PathBuf::from("/tmp/bazel-x/ws/bazel-out/x"),
                PathBuf::from("/tmp/other/a.rs"),
            ],
        );
        assert_eq!(trigger, vec![PathBuf::from("/tmp/bazel-x/ws/src/a.rs")]);
    }

    #[test]
    fn watch_keeps_changes_under_a_dx_named_parent() {
        let root = Path::new("/home/u/.dx/ws");
        let trigger = coalesce_watch_paths(
            &[root],
            vec![
                PathBuf::from("/home/u/.dx/ws/BUILD.bazel"),
                PathBuf::from("/home/u/.dx/ws/.cache/dx/current"),
            ],
        );
        assert_eq!(trigger, vec![PathBuf::from("/home/u/.dx/ws/BUILD.bazel")]);
    }

    #[test]
    fn watch_keeps_nested_dirs_named_like_bazel_outputs() {
        assert!(should_watch_path(Path::new("tools/bazel-rules/a.rs")));
        assert!(should_watch_path(Path::new(
            "third_party/bazel-skylib-ext/a.bzl"
        )));
        assert!(should_watch_path(Path::new("src/.dx/a.rs")));
        assert!(!should_watch_path(Path::new("tools/.git/index")));
        assert!(!should_watch_path(Path::new("bazel-out/x")));
        assert!(!should_watch_path(Path::new(".cache/dx/current")));
        for file in state::RENDERED {
            assert!(!should_watch_path(Path::new(file)), "{file}");
        }
        assert!(!should_watch_path(Path::new(
            ".dx/schema/security.schema.json"
        )));
        assert!(should_watch_path(Path::new(".dx/config/ruff/extra.toml")));
    }

    #[test]
    fn watch_matches_events_against_the_canonical_root() {
        let trigger = coalesce_watch_paths(
            &[Path::new("/var/ws"), Path::new("/private/var/ws")],
            vec![
                PathBuf::from("/private/var/ws/src/a.rs"),
                PathBuf::from("/private/var/ws/.git/index"),
            ],
        );
        assert_eq!(trigger, vec![PathBuf::from("/private/var/ws/src/a.rs")]);
    }

    #[test]
    fn watch_session_drops_changes_made_before_it_started() {
        let scratch = dx_test_scratch::tempdir("dx-watch-before-start-");
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("src")).expect("src");
        fs::write(root.join("src/early.rs"), "").expect("early");
        let session = WatchSession::start_with(&root, &[], false).expect("session");
        fs::write(root.join("src/late.rs"), "").expect("late");
        let seen = wait_for(&session, "late.rs");
        assert!(
            seen.iter().all(|path| path.ends_with("late.rs")),
            "{seen:?}"
        );
    }
}
