#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! The 7 GB macOS arm64 runner gets less Bazel memory pressure; every other host is untouched.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    fn run(os: &str, arch: &str) -> (String, String) {
        let scratch = dx_test_scratch::scratch("small_arm_mac").unwrap();
        let work = scratch.path();
        let rc = work.join("user.bazelrc");
        let env_file = work.join("github_env");
        fs::write(&rc, "common --local_resources=memory=HOST_RAM*.25\n").expect("rc");
        fs::write(&env_file, "").expect("env file");
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_SMALL_ARM_MAC_SH"))
            .current_dir(work)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("RUNNER_OS", os)
            .env("RUNNER_ARCH", arch)
            .env("GITHUB_ENV", &env_file)
            .output()
            .expect("run script");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        (
            fs::read_to_string(&rc).expect("rc"),
            fs::read_to_string(&env_file).expect("env file"),
        )
    }

    #[test]
    fn macos_arm64_untracks_state_shrinks_local_actions_and_nested_heap() {
        let (rc, env) = run("macOS", "ARM64");
        let lines: Vec<&str> = rc.lines().collect();
        assert_eq!(
            lines,
            [
                "common --local_resources=memory=HOST_RAM*.25",
                "common --notrack_incremental_state",
                "common --local_resources=memory=HOST_RAM*.2",
            ]
        );
        assert_eq!(env, "DX_NESTED_BAZEL_HEAP=1g\n");
    }

    #[test]
    fn every_other_host_is_left_alone() {
        for (os, arch) in [
            ("macOS", "X64"),
            ("Linux", "ARM64"),
            ("Linux", "X64"),
            ("Windows", "ARM64"),
            ("Windows", "X64"),
        ] {
            let (rc, env) = run(os, arch);
            assert_eq!(
                rc, "common --local_resources=memory=HOST_RAM*.25\n",
                "{os} {arch}"
            );
            assert_eq!(env, "", "{os} {arch}");
        }
    }
}
