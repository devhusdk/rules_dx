#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::process::Command;

    fn run(os: &str, arch: &str) -> (String, String) {
        let scratch = dx_test_scratch::tempdir("small_arm_mac");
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
            .run_output()
            .expect("run script");
        dx_testing::assert_success(&done);
        (
            fs::read_to_string(&rc).expect("rc"),
            fs::read_to_string(&env_file).expect("env file"),
        )
    }

    #[test]
    fn macos_arm64_untracks_build_state_and_shrinks_local_actions_server_and_nested_heap() {
        let (rc, env) = run("macOS", "ARM64");
        let lines: Vec<&str> = rc.lines().collect();
        assert_eq!(
            lines,
            [
                "common --local_resources=memory=HOST_RAM*.25",
                "common --notrack_incremental_state",
                "cquery --track_incremental_state",
                "aquery --track_incremental_state",
                "common --local_resources=memory=HOST_RAM*.2",
                "startup --host_jvm_args=-Xmx4g",
                "startup --host_jvm_args=-XX:+UseCompactObjectHeaders",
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
