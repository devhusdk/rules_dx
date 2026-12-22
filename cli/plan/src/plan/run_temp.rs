use core::sync::atomic::{AtomicU64, Ordering};
use dx_path::state;
use dx_path::state::RESULTS;
use dx_process_core::owned_dir::OwnedDir;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);

const RUN_KIND: &str = "dx-run";

static STOP_CLEANUP: Mutex<Option<PathBuf>> = Mutex::new(None);

#[must_use]
#[inline]
pub fn bep_path(temp_dir: &Path, pid: u32, nonce: u64) -> PathBuf {
    temp_dir.join(format!("dx-bep-{pid}-{nonce}.bin"))
}

#[must_use]
#[inline]
pub fn results_path(workspace: &Path) -> PathBuf {
    state::local_dir(workspace).join(RESULTS)
}

#[must_use]
#[inline]
pub fn run_id(pid: u32, nonce: u64, temp_dir: &Path) -> String {
    let suffix = temp_dir
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(&format!("{RUN_KIND}-{pid}-")))
        .filter(|suffix| !suffix.is_empty());
    suffix.map_or_else(
        || format!("{pid}-{nonce}"),
        |name| format!("{pid}-{nonce}-{name}"),
    )
}

#[must_use]
#[inline]
pub fn intended_path(temp_dir: &Path, pid: u32, nonce: u64) -> PathBuf {
    temp_dir.join(format!("dx-generate-{pid}-{nonce}.json"))
}

#[must_use]
#[inline]
pub fn patch_path(temp_dir: &Path, pid: u32, nonce: u64) -> PathBuf {
    temp_dir.join(format!("dx-generate-{pid}-{nonce}.patch"))
}

#[inline]
pub fn run_nonce() -> u64 {
    RUN_COUNTER.fetch_add(1, Ordering::Relaxed)
}

#[inline]
pub fn create_run_temp_dir(base: &Path) -> io::Result<(OwnedDir, u64)> {
    Ok((OwnedDir::create(base, RUN_KIND)?, run_nonce()))
}

#[inline]
pub fn remove_on_stop(path: &Path) {
    *STOP_CLEANUP.lock().unwrap_or_else(PoisonError::into_inner) = Some(path.to_path_buf());
}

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
    use std::fs;
    use std::process;

    #[test]
    fn run_id_is_stable_per_run_and_differs_by_nonce() {
        let dir = Path::new("/tmp/dx-run-7-AbC123");
        assert_eq!(run_id(7, 1, dir), "7-1-AbC123");
        assert_eq!(run_id(7, 1, dir), run_id(7, 1, dir));
        assert_ne!(run_id(7, 1, dir), run_id(7, 2, dir));
        assert_eq!(run_id(7, 1, Path::new("/tmp/harness")), "7-1");
    }

    #[test]
    fn clean_for_stop_removes_the_registered_run_dir_once() {
        let base = dx_test_scratch::tempdir("dx-run-temp-");
        let (dir, nonce) = create_run_temp_dir(base.path()).expect("run dir");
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
    fn bep_paths_are_unique_per_run() {
        let dir = Path::new("/tmp/dx");
        assert_eq!(
            bep_path(dir, 42, 0),
            PathBuf::from("/tmp/dx/dx-bep-42-0.bin")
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
    fn run_ids_of_real_run_dirs_carry_the_dir_suffix() {
        let base = dx_test_scratch::tempdir("dx-run-temp-");
        let pid = process::id();
        let runs = [(); 2].map(|()| create_run_temp_dir(base.path()).expect("run dir"));
        for (dir, nonce) in &runs {
            assert_eq!(dir.path().parent(), Some(base.path()));
            let id = run_id(pid, *nonce, dir.path());
            let suffix = id
                .strip_prefix(&format!("{pid}-{nonce}-"))
                .unwrap_or_else(|| {
                    panic!("{id} must carry the suffix of {}", dir.path().display())
                });
            assert!(dir.path().to_string_lossy().ends_with(suffix), "{id}");
        }
    }
}
