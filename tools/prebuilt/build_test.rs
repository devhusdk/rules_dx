#[cfg(test)]
mod tests {
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::process::Command;

    const BAZEL: &str = r#"command=$1
for arg; do
  if [ "$command" = test ] && [ "$arg" = "$(cat failing)" ]; then exit 3; fi
done
if [ "$command" = run ]; then mkdir -p "$arg" && echo tool > "$arg/dx-tool"; fi
"#;

    fn build(failing: &str) -> (bool, bool) {
        let dir = tempdir("prebuilt-build");
        write_file(dir.path(), "failing", failing);
        dx_testing::shell_script(&dir.path().join("bin/bazel"), BAZEL);
        let output = Command::new("bash")
            .arg(dx_testing::env_file("DX_PREBUILT_BUILD"))
            .arg(dir.path().join("stage"))
            .current_dir(dir.path())
            .env(
                "PATH",
                dx_testing::path_prepended([dir.path().join("bin").as_path()]),
            )
            .run_output()
            .expect("run build.sh");
        (
            output.status.success(),
            dir.path().join("stage/dx-tool").exists(),
        )
    }

    #[test]
    fn passing_tests_stage_the_assets() {
        assert_eq!(build("no target fails"), (true, true));
    }

    #[test]
    fn a_recipe_that_builds_other_bytes_the_second_time_stages_nothing() {
        assert_eq!(
            build("//tools/prebuilt:recipes_reproducible"),
            (false, false)
        );
    }

    #[test]
    fn a_failing_recipe_test_stages_nothing() {
        assert_eq!(build("//tools/prebuilt:recipe_tests"), (false, false));
    }
}
