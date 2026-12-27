#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::process::Command;

    #[test]
    fn every_bazel_command_reads_the_rc_files_of_the_user() {
        let scratch = dx_test_scratch::tempdir("check_coverage_record");
        let workspace = scratch.path().join("workspace");
        let bin = scratch.path().join("bin");
        for dir in [&workspace, &bin] {
            fs::create_dir_all(dir).expect("dir");
        }
        fs::write(workspace.join("MODULE.bazel"), "").expect("MODULE.bazel");
        let _bazel = dx_testing::stub_tool(&bin, "bazel");
        let log = scratch.path().join("calls");
        let mut command = Command::new(dx_testing::env_file("DX_CHECK_COVERAGE"));
        let done = dx_testing::hermetic_env(&mut command, scratch.path())
            .args(["--record", "list.txt"])
            .current_dir(&workspace)
            .env_remove("BAZEL_TEST")
            .env("BUILD_WORKSPACE_DIRECTORY", &workspace)
            .env("BUILD_WORKING_DIRECTORY", &workspace)
            .env("FAKE_BEPS", scratch.path())
            .env("FAKE_LOG", &log)
            .env("FAKE_QUERY", "checked")
            .env("PATH", dx_testing::path_prepended([&bin]))
            .run_output()
            .expect("run check_coverage");
        let calls = fs::read_to_string(&log).unwrap_or_else(|error| panic!("{error}: {done:?}"));
        for verb in ["query", "build"] {
            assert!(
                calls.lines().any(|call| call.starts_with(verb)),
                "no plain {verb}: {calls}{done:?}"
            );
        }
        assert!(!calls.contains("--nohome_rc"), "{calls}");
    }
}
