use core::sync::atomic::{AtomicU64, Ordering};
use dx_atomic_fs::lease;
use dx_path::state;
use dx_path::state::RESULTS;
use dx_process_core::procs;
use std::fs;
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

const OWNER_LOCK: &str = "owner.lock";

static STOP_CLEANUP: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Run temp dir.
#[derive(Debug)]
pub struct RunTempDir {
    dir: tempfile::TempDir,
    owner: Option<File>,
}

impl RunTempDir {
    /// Close.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn close(self) -> io::Result<()> {
        drop(self.owner);
        match self.dir.close() {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
    /// Path.
    #[must_use]
    #[inline]
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

/// Bep path.
#[must_use]
#[inline]
pub fn bep_path(temp_dir: &Path, pid: u32, nonce: u64) -> PathBuf {
    temp_dir.join(format!("dx-bep-{pid}-{nonce}.json"))
}

/// Results path.
#[must_use]
#[inline]
pub fn results_path(workspace: &Path) -> PathBuf {
    state::local_dir(workspace).join(RESULTS)
}

/// Run id.
#[must_use]
#[inline]
pub fn run_id(pid: u32, nonce: u64, temp_dir: &Path) -> String {
    let suffix = temp_dir
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| {
            name.strip_prefix(&format!("dx-run-{pid}-"))
                .or_else(|| name.strip_prefix("dx-run-"))
        })
        .filter(|suffix| !suffix.is_empty());
    suffix.map_or_else(
        || format!("{pid}-{nonce}"),
        |name| format!("{pid}-{nonce}-{name}"),
    )
}

/// Intended path.
#[must_use]
#[inline]
pub fn intended_path(temp_dir: &Path, pid: u32, nonce: u64) -> PathBuf {
    temp_dir.join(format!("dx-generate-{pid}-{nonce}.json"))
}

/// Patch path.
#[must_use]
#[inline]
pub fn patch_path(temp_dir: &Path, pid: u32, nonce: u64) -> PathBuf {
    temp_dir.join(format!("dx-generate-{pid}-{nonce}.patch"))
}

/// Run nonce.
#[inline]
pub fn run_nonce() -> u64 {
    RUN_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Create run temp dir.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn create_run_temp_dir(base: &Path, pid: u32) -> io::Result<(RunTempDir, u64)> {
    let dir = tempfile::Builder::new()
        .prefix(&format!("dx-run-{pid}-"))
        .tempdir_in(base)?;
    let owner = lease::try_lock_file(&dir.path().join(OWNER_LOCK), true)
        .ok()
        .flatten();
    let nonce = run_nonce();
    Ok((RunTempDir { dir, owner }, nonce))
}

fn run_dir_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("dx-run-")?;
    let (pid, suffix) = rest.split_once('-')?;
    if suffix.is_empty() || pid.is_empty() || !pid.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

/// Remove stale run dirs.
#[inline]
pub fn remove_stale_run_dirs(base: &Path) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(run_dir_pid) else {
            continue;
        };
        if procs::pid_alive(pid) {
            continue;
        }
        let path = entry.path();
        if let Ok(Some(lock)) = lease::try_lock_file(&path.join(OWNER_LOCK), false) {
            drop(lock);
            dx_atomic_fs::discard_dir(&path);
        }
    }
}

/// Remove on stop.
#[inline]
pub fn remove_on_stop(path: &Path) {
    *STOP_CLEANUP.lock().unwrap_or_else(PoisonError::into_inner) = Some(path.to_path_buf());
}

/// Clean for stop.
#[must_use]
#[inline]
pub fn clean_for_stop() -> MutexGuard<'static, Option<PathBuf>> {
    let mut slot = STOP_CLEANUP.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(path) = slot.take() {
        dx_atomic_fs::discard_dir(path);
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::iter;
    use std::env;
    use std::fs;
    use std::process;

    #[test]
    fn run_id_is_stable_per_run_and_differs_by_nonce() {
        let dir = Path::new("/tmp/dx-run-7-AbC123");
        assert_eq!(run_id(7, 1, dir), "7-1-AbC123");
        assert_eq!(run_id(7, 1, Path::new("/tmp/dx-run-AbC123")), "7-1-AbC123");
        assert_eq!(run_id(7, 1, dir), run_id(7, 1, dir));
        assert_ne!(run_id(7, 1, dir), run_id(7, 2, dir));
        assert_eq!(run_id(7, 1, Path::new("/tmp/harness")), "7-1");
    }

    #[test]
    fn clean_for_stop_removes_the_registered_run_dir_once() {
        let (dir, nonce) = create_run_temp_dir(&env::temp_dir(), 7).expect("run dir");
        let path = dir.path().to_path_buf();
        fs::write(bep_path(&path, 7, nonce), b"{}").expect("bep file");
        remove_on_stop(&path);
        drop(clean_for_stop());
        assert!(!path.exists(), "{} must be removed", path.display());
        let second = clean_for_stop();
        assert!(second.is_none(), "a second cleanup must be a no-op");
        drop(second);
        drop(dir);
    }

    #[test]
    fn remove_stale_run_dirs_keeps_live_and_removes_gone_owners() {
        let base = dx_test_scratch::scratch("dx-run-sweep-").unwrap();
        let base_second = base.path();
        let gone = base_second.join("dx-run-999999-abc");
        fs::create_dir_all(&gone).expect("gone dir");
        fs::write(gone.join(OWNER_LOCK), b"").expect("gone lock");
        fs::write(gone.join("dx-bep-1-0.json"), b"{}").expect("gone file");
        let (live, _) = create_run_temp_dir(base_second, process::id()).expect("live dir");
        let unlocked = base_second.join("dx-run-1-nolock");
        fs::create_dir_all(&unlocked).expect("nolock dir");
        let old_format = base_second.join("dx-run-abcdef");
        fs::create_dir_all(&old_format).expect("old dir");
        let bep = base_second.join("dx-bep-1-0.json");
        fs::write(&bep, b"{}").expect("bep");
        remove_stale_run_dirs(base_second);
        assert!(!gone.exists(), "a dir with an unlocked owner must go");
        assert!(live.path().is_dir(), "a held dir must stay");
        assert!(unlocked.is_dir(), "a dir without owner.lock must stay");
        assert!(old_format.is_dir(), "an old-format dir must stay");
        assert!(bep.is_file(), "other dx files must stay");
        live.close().expect("close live");
    }

    #[test]
    fn remove_stale_run_dirs_keeps_a_live_owner_before_it_locks() {
        let base = dx_test_scratch::scratch("dx-run-sweep-live-").unwrap();
        let opening = base.path().join(format!("dx-run-{}-abc", process::id()));
        fs::create_dir_all(&opening).expect("opening dir");
        fs::write(opening.join(OWNER_LOCK), b"").expect("unlocked owner");
        remove_stale_run_dirs(base.path());
        assert!(opening.is_dir(), "a live owner's dir must stay");
    }

    #[test]
    fn close_tolerates_a_dir_already_removed() {
        let (dir, _) = create_run_temp_dir(&env::temp_dir(), 7).expect("run dir");
        fs::remove_dir_all(dir.path()).expect("swept");
        dir.close().expect("close after sweep");
    }

    #[test]
    fn bep_paths_are_unique_per_run() {
        let dir = Path::new("/tmp/dx");
        assert_eq!(
            bep_path(dir, 42, 0),
            PathBuf::from("/tmp/dx/dx-bep-42-0.json")
        );
        assert_ne!(bep_path(dir, 42, 0), bep_path(dir, 42, 1));
        assert_ne!(bep_path(dir, 42, 0), bep_path(dir, 43, 0));
    }

    #[test]
    fn run_nonces_are_unique_in_process() {
        use std::collections::HashSet;
        let seen: HashSet<u64> = iter::repeat_with(run_nonce).take(512).collect();
        assert_eq!(seen.len(), 512, "counter-backed nonces must not repeat");
    }

    #[test]
    fn create_run_temp_dir_is_unique_and_real() {
        let base = env::temp_dir();
        let (first, first_nonce) = create_run_temp_dir(&base, 7).expect("first run dir");
        let (second, second_nonce) = create_run_temp_dir(&base, 7).expect("second run dir");
        assert_ne!(
            first.path(),
            second.path(),
            "concurrent runs must never share a directory"
        );
        assert_ne!(first_nonce, second_nonce);
        assert!(first.path().is_dir() && second.path().is_dir());
        assert_eq!(first.path().parent(), Some(base.as_path()));
        assert_eq!(second.path().parent(), Some(base.as_path()));
        for dir in [&first, &second] {
            let name = dir
                .path()
                .file_name()
                .expect("run dir has a file name")
                .to_string_lossy();
            assert!(
                name.starts_with("dx-run-7-"),
                "run dir {name:?} must carry the dx-run-7- prefix"
            );
            assert!(dir.path().join(OWNER_LOCK).is_file());
        }
        first.close().expect("cleanup first");
        second.close().expect("cleanup second");
    }
}
