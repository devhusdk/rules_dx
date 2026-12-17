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
pub const IDE: &str = "ide";
pub const PROFILE: &str = "profile";
pub const LAUNCHER: &str = "launcher";
pub const FINGERPRINT: &str = "fingerprint";
pub const SYNC_LOCK: &str = "sync.lock";
pub const SYNC_FINGERPRINT: &str = "sync.fingerprint";
pub const RULE_GRAPH: &str = "rule_graph";
pub const TEST_SUPPORT: &str = "test_support";
pub const SCOPED_SOURCES: &str = "scoped_sources";
pub const GENERATE_CLEAN: &str = "generate_clean";
pub const MODULE_FRESH: &str = "module_fresh";
pub const REMOTE_CACHE_LAST_RUN: &str = "remote_cache_last_run.json";
pub const DIGEST_STAT_CACHE: &str = "digest_stat_cache";
pub const INPUT_STAT_CACHE: &str = "input_stat_cache";
pub const STAMP_STAT_CACHE: &str = "stamp_stat_cache";
pub const AFFECTED_BASELINE: &str = "affected_baseline";
pub const QUALITY_SET: &str = "quality_set";
pub const QUALITY_CLEAN: &str = "quality_clean";
pub const RC_SOURCES: &str = "rc_sources";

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
    SYNC_FINGERPRINT,
];

pub const CLEAN_ENTRIES: [&str; 27] = [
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
    FINGERPRINT,
    SYNC_FINGERPRINT,
    RULE_GRAPH,
    TEST_SUPPORT,
    "skipped_targets",
    SCOPED_SOURCES,
    GENERATE_CLEAN,
    MODULE_FRESH,
    REMOTE_CACHE_LAST_RUN,
    DIGEST_STAT_CACHE,
    INPUT_STAT_CACHE,
    STAMP_STAT_CACHE,
    AFFECTED_BASELINE,
    QUALITY_SET,
    QUALITY_CLEAN,
    RC_SOURCES,
];

#[must_use]
#[inline]
pub fn rebuilt_local_entry(entry: &str) -> bool {
    CLEAN_ENTRIES.contains(&entry) || LOCAL_ENTRIES.contains(&entry) || entry == LAUNCHER
}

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
pub fn fingerprint_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(FINGERPRINT)
}

#[must_use]
#[inline]
pub fn sync_fingerprint_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(SYNC_FINGERPRINT)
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
pub fn affected_baseline_dir(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(AFFECTED_BASELINE)
}

#[must_use]
#[inline]
pub fn rc_sources_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(RC_SOURCES)
}

#[must_use]
#[inline]
pub fn launcher_dir(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(LAUNCHER)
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
    fn ide_and_launcher_dirs_live_under_local() {
        let ws = Path::new("ws");
        assert_eq!(IDE, "ide");
        assert_eq!(launcher_dir(ws), local_dir(ws).join("launcher"));
        assert!(!LOCAL_ENTRIES.contains(&IDE));
        assert!(!LOCAL_ENTRIES.contains(&LAUNCHER));
    }

    #[test]
    fn sync_fingerprint_is_managed_and_cleaned() {
        let ws = Path::new("ws");
        assert_eq!(
            sync_fingerprint_path(ws),
            local_dir(ws).join(SYNC_FINGERPRINT)
        );
        assert_ne!(SYNC_FINGERPRINT, FINGERPRINT);
        assert!(LOCAL_ENTRIES.contains(&SYNC_FINGERPRINT));
        assert!(CLEAN_ENTRIES.contains(&SYNC_FINGERPRINT));
    }

    #[test]
    fn only_dx_state_is_rebuilt_and_user_data_is_not() {
        for entry in CLEAN_ENTRIES
            .iter()
            .chain(&LOCAL_ENTRIES)
            .chain(&[LAUNCHER])
        {
            assert!(rebuilt_local_entry(entry), "{entry}");
        }
        for kept in [FUZZ, BENCH, ADVISORY, TIMINGS, "notes", ""] {
            assert!(!rebuilt_local_entry(kept), "{kept}");
        }
    }

    #[test]
    fn clean_keeps_user_data_and_the_running_launcher() {
        for kept in [FUZZ, BENCH, ADVISORY, LAUNCHER, COMMIT_LOCK] {
            assert!(!CLEAN_ENTRIES.contains(&kept), "{kept}");
        }
    }
}
