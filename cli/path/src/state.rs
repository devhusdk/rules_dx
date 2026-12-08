use std::path::{Path, PathBuf};

/// Dx dir.
pub const DX_DIR: &str = ".dx";
/// Local dir.
pub const LOCAL_DIR: &str = ".dx/local";
/// The Bazel preset every dx command rewrites from `dx.toml`, so deleting it loses nothing.
pub const PRESET: &str = ".dx/bazelrc";

/// Setups.
pub const SETUPS: &str = "setups";
/// Current.
pub const CURRENT: &str = "current";
/// Current next.
pub const CURRENT_NEXT: &str = "current.next";
/// Environments.
pub const ENVIRONMENTS: &str = "environments";
/// Generated.
pub const GENERATED: &str = "generated";
/// Bin.
pub const BIN: &str = "bin";
/// Bin next.
pub const BIN_NEXT: &str = "bin.next";
/// Bin prev.
pub const BIN_PREV: &str = "bin.prev";
/// Leases.
pub const LEASES: &str = "leases";
/// Commit lock.
pub const COMMIT_LOCK: &str = ".commit.lock";
/// Commit lock holder.
pub const COMMIT_LOCK_HOLDER: &str = ".commit.lock.holder";
/// Results.
pub const RESULTS: &str = "results.json";
/// Docs.
pub const DOCS: &str = "docs";
/// Timings.
pub const TIMINGS: &str = "timings";
/// Fuzz.
pub const FUZZ: &str = "fuzz";
/// Bench.
pub const BENCH: &str = "bench";
/// Advisory.
pub const ADVISORY: &str = "advisory";
/// Ide.
pub const IDE: &str = "ide";
/// Profile.
pub const PROFILE: &str = "profile";
/// Launcher.
pub const LAUNCHER: &str = "launcher";
/// Fingerprint.
pub const FINGERPRINT: &str = "fingerprint";
/// Sync lock.
pub const SYNC_LOCK: &str = "sync.lock";
/// Sync fingerprint.
pub const SYNC_FINGERPRINT: &str = "sync.fingerprint";
/// Rule graph.
pub const RULE_GRAPH: &str = "rule_graph";
/// Test support.
pub const TEST_SUPPORT: &str = "test_support";
/// Skipped targets.
pub const SKIPPED_TARGETS: &str = "skipped_targets";
/// Scoped sources.
pub const SCOPED_SOURCES: &str = "scoped_sources";
/// Generate clean.
pub const GENERATE_CLEAN: &str = "generate_clean";
/// Module fresh.
pub const MODULE_FRESH: &str = "module_fresh";

/// Local entries.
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

/// Clean entries.
pub const CLEAN_ENTRIES: [&str; 19] = [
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
    SKIPPED_TARGETS,
    SCOPED_SOURCES,
    GENERATE_CLEAN,
    MODULE_FRESH,
];

/// Whether a local dir entry holds only state dx rebuilds.
#[must_use]
#[inline]
pub fn rebuilt_local_entry(entry: &str) -> bool {
    CLEAN_ENTRIES.contains(&entry) || LOCAL_ENTRIES.contains(&entry) || entry == LAUNCHER
}

#[must_use]
/// Dx dir.
#[inline]
pub fn dx_dir(workspace: &Path) -> PathBuf {
    workspace.join(DX_DIR)
}

#[must_use]
/// Local dir.
#[inline]
pub fn local_dir(workspace: &Path) -> PathBuf {
    dx_dir(workspace).join("local")
}

#[must_use]
/// Fingerprint path.
#[inline]
pub fn fingerprint_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(FINGERPRINT)
}

#[must_use]
/// Sync fingerprint path.
#[inline]
pub fn sync_fingerprint_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(SYNC_FINGERPRINT)
}

#[must_use]
/// Sync lock path.
#[inline]
pub fn sync_lock_path(workspace: &Path) -> PathBuf {
    local_dir(workspace).join(SYNC_LOCK)
}

#[must_use]
/// Launcher dir.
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
