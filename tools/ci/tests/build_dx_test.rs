#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::Path;

    fn build_dx(work: &Path, os: &str, binary: &str, vars: &[(&str, &str)]) -> String {
        fs::create_dir_all(work.join("out/cli/cli")).expect("out dir");
        fs::write(work.join("out/cli/cli").join(binary), "dx binary").expect("dx");
        let bazel = work.join("bazel_fake");
        dx_testing::shell_script(&bazel, "echo \"$*\" >> calls\nln -s out bazel-bin\n");
        let done = dx_testing::script_command(&work.join("bin"))
            .arg(dx_testing::env_file("DX_BUILD_DX_SH"))
            .current_dir(work)
            .env("BAZEL_BIN", dx_testing::script_path(&bazel))
            .env("GITHUB_PATH", work.join("github_path"))
            .env("RUNNER_OS", os)
            .env("RUNNER_TEMP", work.join("temp"))
            .envs(vars.iter().copied())
            .run_output()
            .expect("run build_dx.sh");
        dx_testing::assert_success(&done);
        dx_testing::read(&work.join("calls"))
    }

    #[test]
    fn dx_is_built_and_located_with_one_bazel_command() {
        for (os, binary) in [("Linux", "dx"), ("macOS", "dx"), ("Windows", "dx.exe")] {
            let scratch = dx_test_scratch::tempdir("build_dx");
            let work = scratch.path();
            let calls = build_dx(
                work,
                os,
                binary,
                &[
                    ("BAZEL_CONFIG", "--config=ci"),
                    ("BB_ARGS", "--remote_cache=x"),
                ],
            );
            let words: Vec<&str> = calls.split_whitespace().collect();
            assert_eq!(calls.lines().count(), 1, "{calls}");
            assert_eq!(words.first(), Some(&"build"), "{calls}");
            assert_eq!(words.last(), Some(&"//cli/cli:dx"), "{calls}");
            assert!(words.contains(&"--config=ci"), "{calls}");
            assert!(words.contains(&"--remote_cache=x"), "{calls}");
            let added = work.join("temp/dx-path");
            assert_eq!(dx_testing::read(&added.join(binary)), "dx binary");
            assert_eq!(
                Path::new(dx_testing::read(&work.join("github_path")).trim_end()),
                added
            );
        }
    }

    #[test]
    fn the_dx_build_writes_its_profile_next_to_those_of_dx() {
        let scratch = dx_test_scratch::tempdir("build_dx_profile");
        let work = scratch.path();
        let profiles = work.join("profiles");
        let calls = build_dx(
            work,
            "Linux",
            "dx",
            &[("DX_PROFILE_DIR", profiles.to_str().expect("utf-8 path"))],
        );
        let flag = format!("--profile={}/setup-dx.json.gz", profiles.display());
        assert!(calls.split_whitespace().any(|word| word == flag), "{calls}");
        assert!(profiles.is_dir(), "Bazel does not create the directory");
        assert!(!build_dx(&work.join("other"), "Linux", "dx", &[]).contains("--profile"));
    }
}
