use core::time::Duration;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use super::managed::{EntryKind, PointerKind, classify, create_pointer, remove_managed};
#[cfg(test)]
use core::cell::Cell;
use core::str;
use dx_path::state;
use std::env;
use std::fs;
use std::process;

/// Commit lock file name.
pub const COMMIT_LOCK_FILE_NAME: &str = state::COMMIT_LOCK;

/// Commit holder file name.
pub const COMMIT_HOLDER_FILE_NAME: &str = state::COMMIT_LOCK_HOLDER;

/// Default commit lock timeout.
pub const DEFAULT_COMMIT_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// Lock error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LockError {
    /// Busy.
    #[error("{}", busy_message(path, holder.as_deref()))]
    Busy {
        /// Holder.
        holder: Option<String>,
        /// Path.
        path: PathBuf,
    },
    /// Lock failed.
    #[error("cannot lock {path:?}: {reason}", path = path.display())]
    LockFailed {
        /// Path concerned.
        path: PathBuf,
        /// Why it failed.
        reason: String,
    },
}

/// Commit error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    /// Foreign.
    #[error("refusing foreign state at {path:?}: {reason}", path = path.display())]
    Foreign {
        /// Path concerned.
        path: PathBuf,
        /// Why it failed.
        reason: String,
    },
    /// Install.
    #[error("commit failed: {reason}")]
    Install {
        /// Why it failed.
        reason: String,
    },
}

/// Managed root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedRoot {
    dir: PathBuf,
}

/// Commit lock.
#[derive(Debug)]
pub struct CommitLock {
    file: File,
}

/// Pointer swap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerSwap {
    /// Current.
    pub current: PathBuf,
    /// Kind.
    pub kind: PointerKind,
    /// Stage.
    pub stage: PathBuf,
    /// Target.
    pub target: PathBuf,
}

/// Tree swap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeSwap {
    /// Current.
    pub current: PathBuf,
    /// Retired.
    pub retired: PathBuf,
    /// Stage.
    pub stage: PathBuf,
}

impl ManagedRoot {
    /// Dir.
    #[must_use]
    #[inline]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Ensure dir.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn ensure_dir(&self) -> Result<(), CommitError> {
        fs::create_dir_all(&self.dir).map_err(|error| CommitError::Install {
            reason: format!("cannot create {}: {error}", self.dir.display()),
        })
    }

    /// Lock path.
    #[must_use]
    #[inline]
    pub fn lock_path(&self) -> PathBuf {
        self.dir.join(COMMIT_LOCK_FILE_NAME)
    }

    /// New.
    #[must_use]
    #[inline]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
}

impl CommitLock {
    /// Into file.
    #[must_use]
    #[inline]
    pub fn into_file(self) -> File {
        self.file
    }
}

/// Busy message.
#[must_use]
#[inline]
pub fn busy_message(path: &Path, holder: Option<&str>) -> String {
    format!(
        "workspace busy: {} holds {}; wait for it to finish, then retry",
        holder.unwrap_or("another dx command"),
        path.display()
    )
}

/// Acquire commit lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn acquire_commit_lock(root: &ManagedRoot, timeout: Duration) -> Result<CommitLock, LockError> {
    let path = root.lock_path();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| LockError::LockFailed {
            path: path.clone(),
            reason: format!("cannot open commit lock: {error}"),
        })?;
    match super::lock_exclusive(&file, timeout) {
        Ok(()) => {
            write_holder(root);
            Ok(CommitLock { file })
        }
        Err(fs::TryLockError::WouldBlock) => Err(LockError::Busy {
            holder: read_holder(root),
            path,
        }),
        // LCOV_EXCL_START - reason: non-contention lock error, issue: 1381
        Err(error) => Err(LockError::LockFailed {
            path,
            reason: format!("cannot lock commit lock: {error}"),
        }),
        // LCOV_EXCL_STOP - reason: end non-contention lock error, issue: 1381
    }
}

fn write_holder(root: &ManagedRoot) {
    let command = env::args_os()
        .nth(1)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let text = format!("dx {command} (pid {})", process::id());
    crate::write_hint(root.dir().join(COMMIT_HOLDER_FILE_NAME), text);
}

fn read_holder(root: &ManagedRoot) -> Option<String> {
    let mut bytes = fs::read(root.dir().join(COMMIT_HOLDER_FILE_NAME)).ok()?;
    bytes.truncate(200);
    let text = match str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) => str::from_utf8(bytes.get(..error.valid_up_to())?).ok()?,
    };
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// Clear stale stage.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn clear_stale_stage(stage: &Path) -> Result<(), CommitError> {
    match fs::symlink_metadata(stage) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && !under_a_file(stage) => Ok(()),
        Err(error) => Err(CommitError::Install {
            reason: format!("cannot inspect stale {}: {error}", stage.display()),
        }),
        Ok(meta) => {
            if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
                return Err(CommitError::Foreign {
                    path: stage.to_path_buf(),
                    reason: format!(
                        "stale {} is a directory; refusing to adopt foreign state",
                        stage.display()
                    ),
                });
            }
            remove_managed(stage).map_err(|error| CommitError::Install {
                reason: format!("cannot clear stale {}: {error}", stage.display()),
            })
        }
    }
}

fn under_a_file(path: &Path) -> bool {
    path.ancestors().skip(1).any(Path::is_file)
}

/// Publish pointer swap.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn publish_pointer_swap(swap: &PointerSwap) -> Result<(), CommitError> {
    clear_stale_stage(&swap.stage)?;
    create_pointer(&swap.target, &swap.stage, swap.kind).map_err(|error| CommitError::Install {
        reason: format!("cannot stage {}: {error}", swap.stage.display()),
    })?;
    fs::rename(&swap.stage, &swap.current).map_err(|error| {
        drop(remove_managed(&swap.stage));
        CommitError::Install {
            reason: format!(
                "cannot publish {}: {error}; the prior pointer is preserved",
                swap.current.display()
            ),
        }
    })
}

/// Recover tree swap.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn recover_tree_swap(swap: &TreeSwap) -> Result<(), CommitError> {
    let present = |path: &Path| classify(path).is_ok_and(|kind| kind != EntryKind::Missing);
    if !present(&swap.retired) || present(&swap.current) {
        return Ok(());
    }
    fs::rename(&swap.retired, &swap.current).map_err(|error| CommitError::Install {
        reason: format!("cannot restore interrupted tree: {error}"),
    })
}

/// Publish tree swap.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn publish_tree_swap(swap: &TreeSwap) -> Result<(), CommitError> {
    publish_tree_swap_with(swap, &|from, to| fs::rename(from, to))?;
    crate::discard_dir(&swap.retired);
    Ok(())
}

fn publish_tree_swap_with(
    swap: &TreeSwap,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), CommitError> {
    let retired = classify(&swap.current).is_ok_and(|kind| kind != EntryKind::Missing);
    if retired {
        rename(&swap.current, &swap.retired).map_err(|error| CommitError::Install {
            reason: format!("cannot retire current tree: {error}"),
        })?;
    }
    if let Err(error) = rename(&swap.stage, &swap.current) {
        let reason = match retired.then(|| rename(&swap.retired, &swap.current)) {
            Some(Err(e2)) => {
                format!("cannot publish staged tree: {error}; cannot restore previous tree: {e2}")
            }
            _ => format!("cannot publish staged tree: {error}"),
        };
        return Err(CommitError::Install { reason });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(not(windows))]
    use std::os::unix::fs as unix_fs;
    #[cfg(windows)]
    use std::os::windows::fs as windows_fs;

    use super::*;

    fn root_at(dir: &Path) -> ManagedRoot {
        ManagedRoot::new(dir.to_path_buf())
    }

    #[test]
    fn second_acquire_reports_busy_with_the_lock_path() {
        let scratch = dx_test_scratch::scratch("dx-commit-lock-").unwrap();
        let _holding = dx_testing::holding();
        let root = root_at(&state::local_dir(scratch.path()));
        root.ensure_dir().expect("root");
        assert_eq!(root.dir(), state::local_dir(scratch.path()));
        assert_eq!(
            root.lock_path(),
            state::local_dir(scratch.path()).join(COMMIT_LOCK_FILE_NAME)
        );
        let held = acquire_commit_lock(&root, Duration::from_secs(10)).expect("hold commit lock");
        let busy = acquire_commit_lock(&root, Duration::ZERO).expect_err("locked root is busy");
        match &busy {
            &LockError::Busy {
                ref path,
                ref holder,
            } => {
                assert_eq!(path, &root.lock_path());
                let pid = format!("pid {}", process::id());
                assert!(holder.as_deref().expect("holder").contains(&pid));
            }
            &LockError::LockFailed { .. } => panic!("expected busy: {busy:?}"), // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
        }
        assert!(
            busy.to_string()
                .ends_with("wait for it to finish, then retry")
        );
        drop(held);
        drop(acquire_commit_lock(&root, Duration::ZERO).expect("released lock acquires"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn busy_without_a_holder_file_names_another_dx_command() {
        let scratch = dx_test_scratch::scratch("dx-commit-no-holder-").unwrap();
        let root = root_at(&state::local_dir(scratch.path()));
        root.ensure_dir().expect("root");
        let _held = acquire_commit_lock(&root, Duration::from_secs(10)).expect("hold");
        fs::remove_file(root.dir().join(COMMIT_HOLDER_FILE_NAME)).expect("remove holder");
        let busy = acquire_commit_lock(&root, Duration::ZERO).expect_err("busy");
        assert!(busy.to_string().contains("another dx command"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn lock_open_failure_reports_the_path_and_keeps_foreign_state() {
        let scratch = dx_test_scratch::scratch("dx-commit-lock-open-").unwrap();
        let root = root_at(&state::local_dir(scratch.path()));
        root.ensure_dir().expect("root");
        fs::create_dir_all(root.lock_path()).expect("lock is a directory");
        let error = acquire_commit_lock(&root, Duration::from_secs(1)).expect_err("open fails");
        match &error {
            &LockError::LockFailed {
                ref path,
                ref reason,
            } => {
                assert_eq!(path, &root.lock_path());
                assert_ne!(reason, "");
            }
            &LockError::Busy { .. } => {
                panic!("a directory lock file is not busy: {error:?}")
            } // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
        }
        assert!(root.lock_path().is_dir(), "the foreign directory survives");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn root_ensure_refuses_a_blocking_file() {
        let scratch = dx_test_scratch::scratch("dx-commit-root-").unwrap();
        let blocking = state::local_dir(scratch.path());
        fs::create_dir_all(state::dx_dir(scratch.path())).expect("dx dir");
        fs::write(&blocking, "foreign").expect("blocking file");
        let error = root_at(&blocking)
            .ensure_dir()
            .expect_err("file blocks root");
        assert!(matches!(error, CommitError::Install { .. }));
        assert_eq!(fs::read(&blocking).expect("foreign preserved"), b"foreign");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn handed_off_handles_keep_the_lock() {
        let scratch = dx_test_scratch::scratch("dx-commit-handoff-").unwrap();
        let _holding = dx_testing::holding();
        let root = root_at(&state::local_dir(scratch.path()));
        root.ensure_dir().expect("root");
        let lock = acquire_commit_lock(&root, Duration::from_secs(10)).expect("acquire");
        let file = lock.into_file();
        assert!(matches!(
            acquire_commit_lock(&root, Duration::ZERO).expect_err("handle stays locked"),
            LockError::Busy {
                holder: _holder,
                path: _path
            }
        ));
        drop(file);
        drop(acquire_commit_lock(&root, Duration::ZERO).expect("dropped handle releases"));
        scratch.close().expect("cleanup");
    }

    #[cfg(windows)]
    fn symlink_dir(target: &Path, link: &Path) -> io::Result<()> {
        windows_fs::symlink_dir(target, link)
    }

    #[cfg(not(windows))]
    fn symlink_dir(target: &Path, link: &Path) -> io::Result<()> {
        unix_fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
        windows_fs::symlink_file(target, link)
    }

    #[cfg(not(windows))]
    fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
        unix_fs::symlink(target, link)
    }

    fn links_allowed(probe: io::Result<()>) -> bool {
        // LCOV_EXCL_START - reason: hosts that refuse links, issue: 8104
        probe.is_ok()
        // LCOV_EXCL_STOP - reason: end hosts that refuse links, issue: 8104
    }

    #[test]
    fn stale_stage_clear_matches_the_entry_kind() {
        let scratch = dx_test_scratch::scratch("dx-commit-stage-kinds-").unwrap();
        let stage = scratch.path().join("current.next");
        assert!(
            clear_stale_stage(&stage).is_ok(),
            "a missing staged entry needs no clearing"
        );

        let probe = scratch.path().join("probe");
        if links_allowed(symlink_dir(Path::new("missing-target"), &probe)) {
            remove_managed(&probe).expect("remove probe");
            symlink_dir(Path::new("missing-target"), &stage).expect("dangling directory link");
            clear_stale_stage(&stage).expect("clear dangling directory link");
            assert!(stage.symlink_metadata().is_err(), "directory link removed");

            let file = scratch.path().join("foreign.txt");
            fs::write(&file, "foreign").expect("foreign file");
            symlink_file(&file, &stage).expect("file link");
            clear_stale_stage(&stage).expect("clear file link");
            assert!(stage.symlink_metadata().is_err(), "file link removed");
            assert!(file.is_file(), "the linked file survives");
        } // LCOV_EXCL_LINE - reason: implicit else on hosts that refuse links, issue: 8104

        fs::write(&stage, "foreign").expect("foreign staged file");
        clear_stale_stage(&stage).expect("clear foreign staged file");
        assert!(stage.symlink_metadata().is_err(), "file removed");

        fs::create_dir_all(&stage).expect("foreign staged dir");
        let error = clear_stale_stage(&stage).expect_err("a staged directory stays refused");
        assert!(matches!(
            error,
            CommitError::Foreign {
                path: _path,
                reason: _reason
            }
        ));
        assert!(stage.is_dir(), "the refused directory survives");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn stale_stage_inside_a_file_reports_without_clearing() {
        let scratch = dx_test_scratch::scratch("dx-commit-stage-parent-").unwrap();
        let file = scratch.path().join("foreign");
        fs::write(&file, "foreign").expect("foreign file");
        let error = clear_stale_stage(&file.join("child")).expect_err("uninspectable stage fails");
        assert!(matches!(error, CommitError::Install { reason: _reason }));
        assert_eq!(fs::read(&file).expect("foreign preserved"), b"foreign");
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn stale_stage_in_a_read_only_directory_reports_without_clearing() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = dx_test_scratch::scratch("dx-commit-stage-readonly-").unwrap();
        let guarded = scratch.path().join("guarded");
        fs::create_dir_all(&guarded).expect("guarded dir");
        let stage = guarded.join("current.next");
        fs::write(&stage, "stale").expect("staged file");
        fs::set_permissions(&guarded, fs::Permissions::from_mode(0o555)).expect("chmod 555");
        let result = clear_stale_stage(&stage);
        fs::set_permissions(&guarded, fs::Permissions::from_mode(0o755)).expect("chmod back");
        if dx_test_scratch::running_as_root() {
            result.expect("root clears the stage");
            assert!(!stage.exists(), "stage cleared");
        } else {
            let error = result.expect_err("unremovable stage fails");
            assert!(matches!(error, CommitError::Install { reason: _reason }));
            assert_eq!(fs::read(&stage).expect("refused stage survives"), b"stale");
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(windows)]
    fn stale_stage_held_open_reports_without_clearing() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let scratch = dx_test_scratch::scratch("dx-commit-stage-held-").unwrap();
        let stage = scratch.path().join("current.next");
        fs::write(&stage, "stale").expect("staged file");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&stage)
            .expect("hold the stage open");
        let error = clear_stale_stage(&stage).expect_err("a held stage fails");
        assert!(matches!(error, CommitError::Install { .. }));
        drop(held);
        assert_eq!(fs::read(&stage).expect("refused stage survives"), b"stale");
        scratch.close().expect("cleanup");
    }

    fn swap_in(dir: &Path, target: &str) -> PointerSwap {
        PointerSwap {
            current: dir.join("current"),
            kind: PointerKind::Directory,
            stage: dir.join("current.next"),
            target: PathBuf::from(target),
        }
    }

    #[test]
    fn publish_fresh_swap_installs_the_pointer() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-fresh-").unwrap();
        let dir = scratch.path().join("setups");
        fs::create_dir_all(&dir).expect("setups dir");
        let swap = swap_in(&dir, "record-a");
        publish_pointer_swap(&swap).expect("fresh publish");
        assert_eq!(
            fs::read_link(&swap.current).expect("pointer target"),
            PathBuf::from("record-a")
        );
        assert!(
            swap.stage.symlink_metadata().is_err(),
            "the staged entry is consumed by the rename"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn republish_same_swap_is_idempotent() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-idempotent-").unwrap();
        let dir = scratch.path().join("setups");
        fs::create_dir_all(&dir).expect("setups dir");
        let swap = swap_in(&dir, "record-a");
        publish_pointer_swap(&swap).expect("first publish");
        publish_pointer_swap(&swap).expect("republish");
        assert_eq!(
            fs::read_link(&swap.current).expect("pointer target"),
            PathBuf::from("record-a")
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn publish_replaces_the_prior_pointer() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-replace-").unwrap();
        let dir = scratch.path().join("setups");
        fs::create_dir_all(&dir).expect("setups dir");
        publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
        publish_pointer_swap(&swap_in(&dir, "record-b")).expect("replacement publish");
        assert_eq!(
            fs::read_link(dir.join("current")).expect("pointer target"),
            PathBuf::from("record-b")
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn publish_clears_a_stale_file_stage_first() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-stale-").unwrap();
        let dir = scratch.path().join("setups");
        fs::create_dir_all(&dir).expect("setups dir");
        fs::write(dir.join("current.next"), "stale").expect("stale stage file");
        publish_pointer_swap(&swap_in(&dir, "record-a")).expect("publish over stale stage");
        assert_eq!(
            fs::read_link(dir.join("current")).expect("pointer target"),
            PathBuf::from("record-a")
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn publish_failure_keeps_the_prior_pointer() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-failure-").unwrap();
        let dir = scratch.path().join("setups");
        fs::create_dir_all(&dir).expect("setups dir");
        publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
        let current = dir.join("current");
        dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
        fs::create_dir_all(&current).expect("blocking directory");
        let marker = current.join("kept.txt");
        fs::write(&marker, "prior").expect("prior marker");
        let error = publish_pointer_swap(&swap_in(&dir, "record-b")).expect_err("rename must fail");
        assert!(matches!(error, CommitError::Install { reason: _reason }));
        assert_eq!(fs::read(&marker).expect("prior state survives"), b"prior");
        scratch.close().expect("cleanup");
    }

    #[test]
    fn publish_stage_failure_keeps_the_prior_pointer() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-stage-").unwrap();
        let dir = scratch.path().join("setups");
        fs::create_dir_all(&dir).expect("setups dir");
        publish_pointer_swap(&swap_in(&dir, "record-a")).expect("first publish");
        let broken = PointerSwap {
            current: dir.join("current"),
            kind: PointerKind::Directory,
            stage: dir.join("absent-parent").join("current.next"),
            target: PathBuf::from("record-b"),
        };
        let error = publish_pointer_swap(&broken).expect_err("staging without a parent fails");
        assert!(matches!(error, CommitError::Install { reason: _reason }));
        assert_eq!(
            fs::read_link(dir.join("current")).expect("prior pointer survives"),
            PathBuf::from("record-a")
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    fn commit_errors_display() {
        let errors = [
            CommitError::Foreign {
                path: PathBuf::from("/ws/.dx/local/current.next"),
                reason: "r".to_owned(),
            },
            CommitError::Install {
                reason: "r".to_owned(),
            },
        ];
        for error in &errors {
            assert_ne!(format!("{error}"), "");
        }
        let busy = LockError::Busy {
            holder: None,
            path: PathBuf::from("/ws/.dx/local/.commit.lock"),
        };
        assert_ne!(format!("{busy}"), "");
    }

    fn tree_swap_in(dir: &Path) -> TreeSwap {
        TreeSwap {
            current: dir.join("bin"),
            retired: dir.join("bin.prev"),
            stage: dir.join("bin.stage"),
        }
    }

    fn install_reason(error: CommitError) -> String {
        match error {
            CommitError::Install { reason } => reason,
            other @ CommitError::Foreign { .. } => {
                panic!("expected install: {other:?}")
            } // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
        }
    }

    #[test]
    fn tree_swap_replaces_the_current_tree_and_drops_the_retired_one() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-").unwrap();
        let swap = tree_swap_in(scratch.path());
        fs::create_dir_all(&swap.current).expect("current");
        fs::write(swap.current.join("old"), "old").expect("old");
        fs::create_dir_all(&swap.stage).expect("stage");
        fs::write(swap.stage.join("new"), "new").expect("new");
        publish_tree_swap(&swap).expect("publish");
        assert!(swap.current.join("new").exists());
        assert!(!swap.current.join("old").exists());
        assert!(!swap.retired.exists());
        assert!(!swap.stage.exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn tree_swap_installs_a_fresh_tree() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-fresh-").unwrap();
        let swap = tree_swap_in(scratch.path());
        fs::create_dir_all(&swap.stage).expect("stage");
        publish_tree_swap(&swap).expect("publish");
        assert!(swap.current.is_dir());
        assert!(!swap.stage.exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn crash_restore_failure_reports_install() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-crash-fail-").unwrap();
        let root = scratch.path();
        let blocker = root.join("blocker");
        fs::write(&blocker, "file blocks dir").expect("blocker file");
        let swap = TreeSwap {
            current: blocker.join("bin"),
            retired: root.join("bin.prev"),
            stage: root.join("bin.stage"),
        };
        fs::create_dir_all(&swap.retired).expect("prev dir");
        let reason = install_reason(recover_tree_swap(&swap).unwrap_err());
        assert!(reason.contains("cannot restore interrupted tree"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn recover_keeps_a_present_current_tree() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-recover-").unwrap();
        let swap = tree_swap_in(scratch.path());
        recover_tree_swap(&swap).expect("nothing retired");
        fs::create_dir_all(&swap.current).expect("current");
        fs::create_dir_all(&swap.retired).expect("retired");
        recover_tree_swap(&swap).expect("current present");
        assert!(swap.current.is_dir());
        assert!(swap.retired.is_dir());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn tree_swap_failures_report_install() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-fail-").unwrap();
        let root = scratch.path();
        let swap = tree_swap_in(root);
        fs::create_dir_all(&swap.current).expect("bin dir");
        fs::create_dir_all(&swap.retired).expect("prev dir");
        fs::write(swap.retired.join("keep"), "keep").expect("occupied prev");
        fs::create_dir_all(&swap.stage).expect("stage dir");
        let reason = install_reason(publish_tree_swap(&swap).unwrap_err());
        assert!(reason.contains("cannot retire current tree"));

        let blocker = root.join("blocker");
        fs::write(&blocker, "file blocks dir").expect("blocker file");
        let broken = TreeSwap {
            current: blocker.join("bin"),
            retired: root.join("other.prev"),
            stage: swap.stage,
        };
        let broken_reason = install_reason(publish_tree_swap(&broken).unwrap_err());
        assert!(broken_reason.contains("cannot publish staged tree"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn tree_swap_publish_failure_restores_previous_tree() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-restore-").unwrap();
        let swap = tree_swap_in(scratch.path());
        fs::create_dir_all(&swap.current).expect("bin dir");
        fs::write(swap.current.join("old"), "old").expect("old");
        let reason = install_reason(publish_tree_swap(&swap).unwrap_err());
        assert!(
            reason.contains("cannot publish staged tree") && !reason.contains("cannot restore")
        );
        assert!(swap.current.join("old").exists());
        assert!(!swap.retired.exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn tree_swap_restore_failure_reports_both() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-both-").unwrap();
        let swap = tree_swap_in(scratch.path());
        fs::create_dir_all(&swap.current).expect("bin dir");
        fs::write(swap.current.join("old"), "old").expect("old");
        fs::create_dir_all(&swap.stage).expect("stage dir");
        let calls = Cell::new(0u32);
        let rename = |from: &Path, to: &Path| {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                fs::rename(from, to)
            } else {
                Err(io::Error::other("locked"))
            }
        };
        let reason = install_reason(publish_tree_swap_with(&swap, &rename).unwrap_err());
        assert!(
            reason.contains("cannot publish staged tree")
                && reason.contains("cannot restore previous tree")
        );
        assert!(!swap.current.exists());
        assert!(swap.retired.join("old").exists());
        recover_tree_swap(&swap).expect("recover");
        assert!(swap.current.join("old").exists());
        scratch.close().expect("cleanup");
    }

    #[test]
    fn busy_keeps_a_holder_label_cut_inside_a_character() {
        let scratch = dx_test_scratch::scratch("dx-commit-holder-cut-").unwrap();
        let root = root_at(&state::local_dir(scratch.path()));
        root.ensure_dir().expect("root");
        let _held = acquire_commit_lock(&root, Duration::from_secs(10)).expect("hold");
        let label = format!("{}\u{e9}tail", "a".repeat(199));
        fs::write(root.dir().join(COMMIT_HOLDER_FILE_NAME), label).expect("holder");
        let busy = acquire_commit_lock(&root, Duration::ZERO).expect_err("busy");
        match busy {
            LockError::Busy { holder, .. } => assert_eq!(holder, Some("a".repeat(199))),
            other @ LockError::LockFailed { .. } => {
                panic!("expected busy: {other:?}")
            } // LCOV_EXCL_LINE - reason: test failure arm, issue: 8104
        }
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn failed_publish_removes_its_staged_pointer() {
        let scratch = dx_test_scratch::scratch("dx-commit-publish-stage-left-").unwrap();
        let dir = scratch.path().join("setups");
        let swap = swap_in(&dir, "record-b");
        fs::create_dir_all(swap.current.join("kept")).expect("blocking directory");
        drop(publish_pointer_swap(&swap).expect_err("rename must fail"));
        assert!(
            fs::symlink_metadata(&swap.stage).is_err(),
            "stage left behind"
        );
        scratch.close().expect("cleanup");
    }

    #[test]
    #[cfg(unix)]
    fn tree_swap_replaces_a_dangling_link_at_current() {
        let scratch = dx_test_scratch::scratch("dx-tree-swap-dangling-").unwrap();
        let swap = tree_swap_in(scratch.path());
        unix_fs::symlink(scratch.path().join("gone"), &swap.current).expect("link");
        fs::create_dir_all(&swap.stage).expect("stage");
        fs::write(swap.stage.join("new"), "new").expect("new");
        publish_tree_swap(&swap).expect("publish over a dangling link");
        assert!(swap.current.join("new").exists());
        drop(fs::symlink_metadata(&swap.retired).expect_err("retired path is gone"));
        scratch.close().expect("cleanup");
    }
}
