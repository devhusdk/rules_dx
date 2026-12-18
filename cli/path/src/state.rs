use std::fs;
use std::path::{Path, PathBuf};

pub const DX_DIR: &str = ".dx";
pub const LOCAL_DIR: &str = ".dx/local";
pub const PRESET: &str = ".dx/bazelrc";

pub const SETUPS: &str = "setups";
pub const CURRENT: &str = "current";
pub const CURRENT_NEXT: &str = "current.next";
pub const ENVIRONMENTS: &str = "environments";
pub const GENERATED: &str = "generated";
pub const BIN: &str = "bin";
pub const BIN_NEXT: &str = "bin.next";
pub const BIN_PREV: &str = "bin.prev";
pub const LEASES: &str = "leases";
pub const COMMIT_LOCK: &str = ".commit.lock";
pub const COMMIT_LOCK_HOLDER: &str = ".commit.lock.holder";
pub const RESULTS: &str = "results.json";
pub const DOCS: &str = "docs";
pub const TIMINGS: &str = "timings";
pub const FUZZ: &str = "fuzz";
pub const BENCH: &str = "bench";
pub const ADVISORY: &str = "advisory";
pub const LAUNCHER: &str = "launcher";
pub const REMOTE_CACHE_RC: &str = "remote_cache.bazelrc";
pub const IDE: &str = "ide";
pub const PROFILE: &str = "profile";
pub const SYNC_LOCK: &str = "sync.lock";
pub const SYNC_TARGETS: &str = "sync.targets";
pub const GENERATE_CLEAN: &str = "generate_clean";
pub const TEST_SUPPORT: &str = "test_support";
pub const QUALITY_MARKS: &str = "quality_marks";
pub const DX_BUILD: &str = "dx_build";
pub const REMOTE_CACHE_LAST_RUN: &str = "remote_cache_last_run.json";
pub const DIGEST_STAT_CACHE: &str = "digest_stat_cache";
pub const INPUT_STAT_CACHE: &str = "input_stat_cache";
pub const STAMP_STAT_CACHE: &str = "stamp_stat_cache";
pub const QUALITY_SET: &str = "quality_set";
pub const OVERRIDE_STAT_CACHES: &str = "override_stat_caches";
pub const QUALITY_SET_ENV: &str = "DX_QUALITY_SET";

pub const LOCAL_ENTRIES: [&str; 13] = [
    SETUPS,
    CURRENT,
    CURRENT_NEXT,
    ENVIRONMENTS,
    GENERATED,
    BIN,
    BIN_NEXT,
    BIN_PREV,
    LEASES,
    COMMIT_LOCK,
    COMMIT_LOCK_HOLDER,
    SYNC_LOCK,
    SYNC_TARGETS,
];

pub const CLEAN_ENTRIES: [&str; 22] = [
    SETUPS,
    ENVIRONMENTS,
    GENERATED,
    BIN,
    BIN_NEXT,
    BIN_PREV,
    IDE,
    DOCS,
    PROFILE,
    RESULTS,
    LEASES,
    SYNC_TARGETS,
    GENERATE_CLEAN,
    TEST_SUPPORT,
    QUALITY_MARKS,
    DX_BUILD,
    REMOTE_CACHE_LAST_RUN,
    DIGEST_STAT_CACHE,
    INPUT_STAT_CACHE,
    STAMP_STAT_CACHE,
    QUALITY_SET,
    OVERRIDE_STAT_CACHES,
];

pub const USER_ENTRIES: [&str; 6] = [ADVISORY, BENCH, FUZZ, LAUNCHER, REMOTE_CACHE_RC, TIMINGS];

#[must_use]
#[inline]
pub fn dx_dir(workspace: &Path) -> PathBuf {
    workspace.join(DX_DIR)
}

#[must_use]
#[inline]
pub fn local_dir(workspace: &Path) -> PathBuf {
    dx_dir(workspace).join("local")
}

#[must_use]
#[inline]
pub fn sync_targets_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(SYNC_TARGETS)
}

#[must_use]
#[inline]
pub fn sync_lock_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(SYNC_LOCK)
}

#[must_use]
#[inline]
pub fn digest_stat_cache_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(DIGEST_STAT_CACHE)
}

#[must_use]
#[inline]
pub fn input_stat_cache_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(INPUT_STAT_CACHE)
}

#[must_use]
#[inline]
pub fn stamp_stat_cache_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(STAMP_STAT_CACHE)
}

#[must_use]
#[inline]
pub fn quality_set_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(QUALITY_SET)
}

#[must_use]
#[inline]
pub fn quality_set_option(families: &str) -> String {
    format!("--repo_env={QUALITY_SET_ENV}={families}")
}

#[must_use]
#[inline]
pub fn read_quality_set(file: &Path) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    let families = text.trim();
    (!families.is_empty() && !families.contains(char::is_whitespace)).then(|| families.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dx_dir_is_one_component_under_the_workspace() {
        let ws = Path::new("ws");
        assert_eq!(dx_dir(ws), ws.join(".dx"));
    }

    #[test]
    fn local_dir_joins_components_one_at_a_time() {
        let ws = Path::new("ws");
        let dir = local_dir(ws);
        let tail: Vec<_> = dir.components().rev().take(2).collect();
        assert_eq!(tail[0].as_os_str(), "local");
        assert_eq!(tail[1].as_os_str(), ".dx");
        assert!(dir.starts_with(ws));
        assert_eq!(LOCAL_DIR, format!("{DX_DIR}/local"));
    }

    #[test]
    fn the_ide_dir_lives_under_local() {
        assert!(!LOCAL_ENTRIES.contains(&IDE));
    }

    #[test]
    fn sync_targets_are_managed_and_cleaned() {
        let ws = Path::new("ws");
        assert_eq!(sync_targets_path(ws), local_dir(ws).join(SYNC_TARGETS));
        assert!(LOCAL_ENTRIES.contains(&SYNC_TARGETS));
        assert!(CLEAN_ENTRIES.contains(&SYNC_TARGETS));
    }

    #[test]
    fn clean_keeps_user_data() {
        for kept in USER_ENTRIES.iter().chain(&[COMMIT_LOCK]) {
            assert!(!CLEAN_ENTRIES.contains(kept), "{kept}");
        }
    }
}
