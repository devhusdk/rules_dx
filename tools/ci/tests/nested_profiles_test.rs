#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    fn run(work: &Path) -> Output {
        Command::new(dx_testing::env_file("DX_INPUT_VALIDATION"))
            .arg("nested-profiles")
            .current_dir(work)
            .env("DX_PROFILE_DIR", work.join("profiles"))
            .run_output()
            .expect("run input_validation_bin")
    }

    fn collect(work: &Path) {
        dx_testing::assert_success(&run(work));
    }

    #[test]
    fn each_test_keeps_the_profiles_of_its_nested_servers() {
        let scratch = dx_test_scratch::tempdir("nested_profiles");
        let work = scratch.path();
        let testlogs = work.join("bazel-out/fast build/testlogs");
        for file in [
            "a/one_test/test.outputs/command-1.profile.gz",
            "a/one_test/test.outputs/command-2.profile.gz",
            "a/one_test/test.outputs/report.xml",
            "a/one_test/test.log",
            "b/two_test/shard_1_of_2/test.outputs/command-1.profile.gz",
            "b/other_test/test.outputs/report.xml",
        ] {
            dx_testing::write(&testlogs.join(file), file);
        }
        collect(work);
        let kept = work.join("profiles/nested/fast build/testlogs");
        for file in [
            "a/one_test/test.outputs/command-1.profile.gz",
            "a/one_test/test.outputs/command-2.profile.gz",
            "b/two_test/shard_1_of_2/test.outputs/command-1.profile.gz",
        ] {
            assert_eq!(dx_testing::read(&kept.join(file)), file);
        }
        assert!(!kept.join("a/one_test/test.outputs/report.xml").exists());
        assert!(!kept.join("a/one_test/test.log").exists());
        assert!(!kept.join("b/other_test").exists());
    }

    #[test]
    fn a_job_that_ran_no_test_keeps_nothing() {
        let scratch = dx_test_scratch::tempdir("nested_profiles_none");
        let work = scratch.path();
        dx_testing::write(&work.join("test.outputs/command-1.profile.gz"), "stray");
        collect(work);
        assert!(!work.join("profiles").exists());
    }

    #[test]
    fn a_failure_is_a_warning_and_the_other_profiles_are_kept() {
        let scratch = dx_test_scratch::tempdir("nested_profiles_fail");
        let work = scratch.path();
        let profile = |config: &str, name: &str| {
            format!("{config}/testlogs/{name}/test.outputs/command-1.profile.gz")
        };
        let saved = [
            profile("a", "one"),
            profile("a", "three"),
            profile("c", "one"),
        ];
        let blocked = profile("a", "two");
        for file in saved.iter().chain([&blocked]) {
            dx_testing::write(&work.join("bazel-out").join(file), file);
        }
        dx_testing::write(&work.join("bazel-out/b/testlogs"), "not a directory");
        dx_testing::write(&work.join("bazel-out/volatile-status.txt"), "");
        let kept = work.join("profiles/nested");
        fs::create_dir_all(kept.join(&blocked)).expect("block the copy");
        let done = run(work);
        assert!(!done.status.success());
        let printed = String::from_utf8_lossy(&done.stdout);
        let warnings: Vec<&str> = printed.lines().collect();
        assert_eq!(warnings.len(), 2, "{printed}");
        assert!(
            warnings.iter().all(|line| line.starts_with("::warning ")),
            "{printed}"
        );
        for file in &saved {
            assert_eq!(&dx_testing::read(&kept.join(file)), file);
        }
    }
}
