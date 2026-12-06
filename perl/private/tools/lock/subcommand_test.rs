//! The crate.
#![expect(
    clippy::disallowed_methods,
    reason = "runs the lock launcher under test, which exits on its own"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::process::Command;

    #[test]
    fn a_manifest_without_a_lock_is_stale() {
        let lock = dx_testing::rlocation(&env::var("LOCK").expect("LOCK")).expect("lock launcher");
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("cpanfile"), "requires 'Clone::PP';\n").expect("cpanfile");
        let output = Command::new(lock)
            .arg("--dir")
            .arg(dir.path())
            .arg("--check")
            .output()
            .expect("run lock");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1i32), "{stderr}");
        assert!(stderr.contains("cpan.lock.json is stale"), "{stderr}");
    }
}
