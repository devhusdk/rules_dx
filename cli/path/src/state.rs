use std::fs;
use std::path::{Path, PathBuf};

pub const DX_DIR: &str = ".dx";
pub const CACHE_DIR: &str = ".cache";
pub const LOCAL_DIR: &str = ".cache/dx";
pub const NODE_MODULES: &str = "node_modules";
pub const PRESET: &str = ".dx/bazelrc";
pub const ATTRIBUTES: &str = ".dx/.gitattributes";
pub const RENDERED: [&str; 2] = [PRESET, ATTRIBUTES];
pub const SCHEMA_DIR: &str = ".dx/schema";
pub const USER_BAZELRC: &str = "user.bazelrc";

pub const SETUPS: &str = "setups";
pub const CURRENT: &str = "current";
pub const CURRENT_NEXT: &str = "current.next";
pub const ENVIRONMENTS: &str = "environments";
pub const GENERATED: &str = "generated";
pub const BIN: &str = "bin";
pub const CONFIG: &str = "config";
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
pub const IDE_LANGUAGES: &str = "ide/languages";
pub const PROFILE: &str = "profile";
pub const SYNC_LOCK: &str = "sync.lock";
pub const SYNC_TARGETS: &str = "sync.targets";
pub const GENERATE_CLEAN: &str = "generate_clean";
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

pub const CLEAN_ENTRIES: [&str; 21] = [
    CONFIG,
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
    workspace.join(CACHE_DIR).join("dx")
}

#[must_use]
#[inline]
pub fn in_dx_dirs(relative: &Path) -> bool {
    relative.starts_with(DX_DIR) || relative.starts_with(LOCAL_DIR)
}

#[must_use]
#[inline]
pub fn is_rendered(relative: &Path) -> bool {
    RENDERED
        .iter()
        .chain(&[SCHEMA_DIR])
        .any(|path| relative.starts_with(path))
}

#[must_use]
#[inline]
pub fn is_dx_dir(dir: &Path) -> bool {
    dir.ends_with(DX_DIR) || dir.ends_with(LOCAL_DIR)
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
        assert_eq!(tail[0].as_os_str(), "dx");
        assert_eq!(tail[1].as_os_str(), CACHE_DIR);
        assert!(dir.starts_with(ws));
        assert_eq!(dir, ws.join(LOCAL_DIR));
    }

    #[test]
    fn only_the_dirs_dx_owns_are_dx_dirs() {
        for (path, inside, dir) in [
            (".dx", true, true),
            (".dx/bazelrc", true, false),
            (".cache/dx", true, true),
            (".cache/dx/bin/ruff", true, false),
            (".cache", false, false),
            (".cache/dxx", false, false),
            (".cache/other/a.py", false, false),
            ("sub/.cache/dx", false, true),
            (".dxx", false, false),
        ] {
            assert_eq!(in_dx_dirs(Path::new(path)), inside, "{path}");
            assert_eq!(is_dx_dir(Path::new(path)), dir, "{path}");
        }
    }

    #[test]
    fn only_the_files_dx_commits_are_rendered() {
        for (path, want) in [
            (PRESET, true),
            (ATTRIBUTES, true),
            (".dx/schema", true),
            (".dx/schema/security.schema.json", true),
            (".dx/bazelrc.txt", false),
            (".dx/schemas/a.json", false),
            (".dx/config/ruff/extra.toml", false),
            ("sub/.dx/schema/a.json", false),
        ] {
            assert_eq!(is_rendered(Path::new(path)), want, "{path}");
        }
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
