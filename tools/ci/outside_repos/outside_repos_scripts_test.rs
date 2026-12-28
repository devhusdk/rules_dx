#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const NAMES: &str = r#"["one","two"]"#;

    fn run(script: &str, work: &Path) -> Output {
        Command::new("bash")
            .arg(dx_testing::env_file(script))
            .current_dir(work)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", work.join("tools").display()),
            )
            .env("GITHUB_OUTPUT", work.join("output"))
            .env("GITHUB_SHA", "abc")
            .env("ONLY", "")
            .env("REPO", "two")
            .env("RUNNER_TEMP", work.join("temp"))
            .run_output()
            .unwrap_or_else(|error| panic!("run {script}: {error}"))
    }

    fn bundle(work: &Path, bazel: &str) -> Output {
        let tools = work.join("tools");
        dx_testing::shell_script(&tools.join("dx"), "echo dx 1.2.3");
        dx_testing::shell_script(&tools.join("jq"), &format!("echo '{NAMES}'"));
        dx_testing::shell_script(&tools.join("bazel"), bazel);
        dx_testing::write(
            &work.join("bazel-bin/tools/ci/outside_repos/outside_repos_bin"),
            "runner",
        );
        dx_testing::write(&work.join("tools/ci/outside_repos/repos.json"), "[]");
        run("DX_BUNDLE_SH", work)
    }

    #[test]
    fn the_bundle_holds_every_file_that_the_run_reads() {
        let (_scratch, work) = dx_testing::canonical_tempdir("bundle");
        let done = bundle(
            &work,
            r#"[ "$1" = run ] || exit 0
mkdir -p "$6"
echo "$2 $4 $5" > "$6/rules_dx-1.2.3.tar.gz""#,
        );
        dx_testing::assert_success(&done);
        let bundled = |path: &str| dx_testing::read(&work.join("temp/bundle").join(path));
        assert_eq!(
            bundled("rules_dx.tar.gz"),
            "//deploy/private/release:source_archive v1.2.3 abc\n"
        );
        assert_eq!(bundled("bin/outside_repos_bin"), "runner");
        assert_eq!(bundled("repos.json"), "[]");
        for tool in ["dx", "bazel"] {
            assert_eq!(
                bundled(&format!("bin/{tool}")),
                dx_testing::read(&work.join("tools").join(tool)),
                "{tool}"
            );
        }
        assert_eq!(
            dx_testing::read(&work.join("output")),
            format!("repos={NAMES}\n")
        );
    }

    #[test]
    fn a_failed_build_names_no_repository() {
        for failing in ["run", "build"] {
            let (_scratch, work) = dx_testing::canonical_tempdir("failed-bundle");
            let done = bundle(
                &work,
                &format!(
                    r#"[ "$1" != {failing} ] || exit 7
[ "$1" = run ] || exit 0
mkdir -p "$6"
: > "$6/rules_dx-1.2.3.tar.gz""#
                ),
            );
            assert_eq!(done.status.code(), Some(7i32), "{failing}");
            assert!(!work.join("output").exists(), "{failing}");
        }
    }

    #[test]
    fn the_run_starts_the_bundled_tools_and_keeps_their_exit_code() {
        for code in [0i32, 1i32] {
            let (_scratch, work) = dx_testing::canonical_tempdir("run");
            let temp = work.join("temp");
            let bin = temp.join("bundle/bin");
            dx_testing::write(
                &bin.join("outside_repos_bin"),
                format!(
                    "#!/bin/sh\n[ -d \"${{10}}\" ] || exit 90\nprintf '%s\\n' \"$(command -v dx)\" \"$(command -v bazel)\" \"$@\"\nexit {code}\n"
                ),
            );
            for tool in ["dx", "bazel"] {
                dx_testing::write(&bin.join(tool), "#!/bin/sh\n");
            }
            let done = run("DX_RUN_SH", &work);
            let path = |name: &str| temp.join(name).display().to_string();
            assert_eq!(done.status.code(), Some(code));
            assert_eq!(
                dx_testing::exit_codes::stdout(&done)
                    .lines()
                    .collect::<Vec<_>>(),
                [
                    path("bundle/bin/dx").as_str(),
                    &path("bundle/bin/bazel"),
                    "--list",
                    &path("bundle/repos.json"),
                    "--dx",
                    &path("bundle/bin/dx"),
                    "--rules-dx",
                    &path("rules_dx"),
                    "--out",
                    &path("out"),
                    "--scratch",
                    &path("scratch"),
                    "--only",
                    "two",
                ]
            );
        }
    }
}
