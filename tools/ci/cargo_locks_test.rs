#[cfg(test)]
mod tests {
    const EXCLUDED: [(&str, &str); 1] = [(
        "gazelle/rust/testdata/",
        "Gazelle only reads these locks, and no build fetches their crates",
    )];

    fn problems(paths: &[&str], listed: &[&str]) -> Vec<String> {
        let locks: Vec<&str> = paths
            .iter()
            .copied()
            .filter(|path| path.rsplit('/').next() == Some("Cargo.lock"))
            .collect();
        let unlisted = locks
            .iter()
            .filter(|lock| {
                !listed.contains(lock) && !EXCLUDED.iter().any(|(prefix, _)| lock.starts_with(prefix))
            })
            .map(|lock| {
                format!("cargo-deny does not check {lock}: add it to CARGO_LOCKS in tools/ci/BUILD.bazel")
            });
        let stale = EXCLUDED
            .iter()
            .filter(|(prefix, _)| !locks.iter().any(|lock| lock.starts_with(prefix)))
            .map(|(prefix, reason)| {
                format!("{prefix} is excluded ({reason}) but holds no Cargo.lock")
            });
        unlisted.chain(stale).collect()
    }

    #[test]
    fn cargo_deny_checks_every_lock_or_says_why_not() {
        let text = dx_testing::read(&dx_testing::env_file("DX_ALL_PATHS_JSON"));
        let paths: Vec<&str> = serde_json::from_str(&text).expect("all_paths.json parses");
        let listed = dx_testing::env_text("DX_CARGO_LOCKS");
        let listed: Vec<&str> = listed
            .split_whitespace()
            .map(|path| path.strip_prefix("./").unwrap_or(path))
            .collect();
        let found = problems(&paths, &listed);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn an_unlisted_lock_and_a_stale_exclusion_are_problems() {
        let excluded = "gazelle/rust/testdata/crates/Cargo.lock";
        let count = |paths: &[&str]| problems(paths, &["Cargo.lock"]).len();
        assert_eq!(count(&["Cargo.lock", "docs/Cargo.lock.md", excluded]), 0);
        assert_eq!(count(&["Cargo.lock", "new/Cargo.lock", excluded]), 1);
        assert_eq!(count(&["Cargo.lock"]), 1);
    }
}
