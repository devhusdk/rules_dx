use std::path::Path;

use dx_module_bazel::compare_module_versions;

const TABLE: &str = include_str!("module_pins.txt");
const LOCK_FILE: &str = "MODULE.bazel.lock";

/// The `(module, version)` pairs dx generate pins so Bazel reads each module file once, not once per version a dependency asks for.
pub fn table() -> Vec<(&'static str, &'static str)> {
    TABLE
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect()
}

/// The highest version of each module whose `MODULE.bazel` the lock records.
pub fn highest_versions(lock: &str) -> Vec<(String, String)> {
    let Ok(lock) = serde_json::from_str::<serde_json::Value>(lock) else {
        return Vec::new();
    };
    let Some(hashes) = lock["registryFileHashes"].as_object() else {
        return Vec::new();
    };
    let mut best: Vec<(String, String)> = Vec::new();
    for key in hashes.keys() {
        let Some((_, rest)) = key.split_once("/modules/") else {
            continue;
        };
        let mut parts = rest.split('/');
        let (Some(name), Some(version), Some("MODULE.bazel"), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        match best.iter_mut().find(|(module, _)| module == name) {
            Some((_, kept)) => {
                if compare_module_versions(version, kept).is_gt() {
                    version.clone_into(kept);
                }
            }
            None => best.push((name.to_owned(), version.to_owned())),
        }
    }
    best
}

/// The versions the consumer's own lock already records; empty without a readable lock.
pub fn locked_versions(root: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(root.join(LOCK_FILE))
        .map(|lock| highest_versions(&lock))
        .unwrap_or_default()
}

/// The version to pin `name` to: the table's, or the lock's when the lock is ahead of it.
pub fn pinned_version(name: &str, tested: &str, locked: &[(String, String)]) -> String {
    locked
        .iter()
        .find(|(module, _)| module == name)
        .map(|(_, version)| version.as_str())
        .filter(|version| compare_module_versions(version, tested).is_gt())
        .unwrap_or(tested)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = r#"{"registryFileHashes": {
        "https://bcr.bazel.build/modules/demo/1.2.0/MODULE.bazel": "a",
        "https://bcr.bazel.build/modules/demo/1.10.0/MODULE.bazel": "b",
        "https://bcr.bazel.build/modules/demo/1.10.0/source.json": "c",
        "https://bcr.bazel.build/bazel_registry.json": "d",
        "https://bcr.bazel.build/modules/other/2.0/MODULE.bazel": "e"
    }}"#;

    fn locked() -> Vec<(String, String)> {
        let mut found = highest_versions(LOCK);
        found.sort();
        found
    }

    #[test]
    fn the_lock_gives_the_highest_module_file_version() {
        assert_eq!(
            locked(),
            [
                ("demo".to_owned(), "1.10.0".to_owned()),
                ("other".to_owned(), "2.0".to_owned())
            ]
        );
    }

    #[test]
    fn a_broken_lock_gives_nothing() {
        assert!(highest_versions("not json").is_empty());
        assert!(highest_versions("{}").is_empty());
    }

    #[test]
    fn a_lock_ahead_of_the_table_wins_and_one_behind_does_not() {
        assert_eq!(pinned_version("demo", "1.9.0", &locked()), "1.10.0");
        assert_eq!(pinned_version("demo", "1.10.0", &locked()), "1.10.0");
        assert_eq!(pinned_version("demo", "2.0.0", &locked()), "2.0.0");
        assert_eq!(pinned_version("absent", "3.0.0", &locked()), "3.0.0");
    }

    #[test]
    fn the_table_lists_each_module_once() {
        let table = table();
        assert!(table.len() > 10, "{table:?}");
        let mut names: Vec<&str> = table.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), table.len());
    }

    #[test]
    fn the_table_matches_the_bare_consumer_lock() {
        let locks = dx_testing::env_files("DX_HARNESS_LOCKS");
        let lock = locks
            .iter()
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name == "bare_cc.MODULE.bazel.lock")
            })
            .unwrap_or_else(|| panic!("no bare_cc lock in {locks:?}"));
        let found = highest_versions(&std::fs::read_to_string(lock).expect("bare_cc lock"));
        let mut stale = Vec::new();
        let mut fresh = String::new();
        for (name, version) in table() {
            let current = found
                .iter()
                .find(|(module, _)| module == name)
                .map_or("", |(_, version)| version.as_str());
            if current != version {
                stale.push(format!("{name}: table {version}, lock {current:?}"));
            }
            fresh.push_str(&format!(
                "{name} {}\n",
                if current.is_empty() { version } else { current }
            ));
        }
        assert!(
            stale.is_empty(),
            "cli/adopt/src/module_pins.txt is stale against tools/testing/nested_cache/bare_cc.MODULE.bazel.lock: {stale:?}\nwrite:\n{fresh}"
        );
    }
}
