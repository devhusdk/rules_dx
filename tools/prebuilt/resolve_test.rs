#[cfg(test)]
mod tests {
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::process::{Command, Output};

    const GH: &str = r#"printf '%s\n' "$@" > asked
cat commit
"#;

    fn resolve(reference: &str, branch: &str, commit: &str) -> (Output, String, String) {
        let dir = tempdir("prebuilt-resolve");
        for (path, text) in [("asked", ""), ("commit", commit), ("output", "")] {
            write_file(dir.path(), path, text);
        }
        dx_testing::shell_script(&dir.path().join("bin/gh"), GH);
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_RESOLVE"))
            .current_dir(dir.path())
            .env(
                "PATH",
                dx_testing::path_prepended([dir.path().join("bin").as_path()]),
            )
            .env("BRANCH", branch)
            .env("GITHUB_OUTPUT", "output")
            .env("GITHUB_REF", reference)
            .env("GITHUB_REPOSITORY", "owner/repo")
            .run_output()
            .expect("run resolve.sh");
        let read = |path: &str| dx_testing::read(&dir.path().join(path));
        (done, read("output"), read("asked"))
    }

    #[test]
    fn a_run_on_main_resolves_exactly_the_named_branch() {
        for branch in ["topic", "feature/x", "a$(touch pwned)*"] {
            let (done, output, asked) = resolve("refs/heads/main", branch, "abc\n");
            dx_testing::assert_success(&done);
            assert_eq!(output, "commit=abc\n");
            for argument in [
                "owner=owner".to_owned(),
                "name=repo".to_owned(),
                format!("ref=refs/heads/{branch}"),
            ] {
                assert!(asked.lines().any(|line| line == argument), "{asked}");
            }
        }
    }

    #[test]
    fn a_run_on_another_ref_or_for_a_missing_branch_fails() {
        for (reference, commit, reason) in [
            ("refs/heads/topic", "abc\n", "--ref main"),
            ("refs/tags/main", "abc\n", "--ref main"),
            ("refs/heads/main", "\n", "has no branch topic"),
        ] {
            let (done, output, _asked) = resolve(reference, "topic", commit);
            dx_testing::assert_exit_code(&done, 1);
            let stdout = String::from_utf8_lossy(&done.stdout);
            assert!(stdout.contains(reason), "{stdout}");
            assert_eq!(output, "");
        }
    }
}
