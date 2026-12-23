#[cfg(test)]
mod tests {
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::process::{Command, Output};

    const GH: &str = r#"printf '%s\n' "$@" > asked
cat commit
"#;

    const PINS: &str = r#"{
  "tools": {},
  "urls": [
    "https://github.com/owner/files/releases/download/{release}/{asset}",
    "https://mirror/{release}/{asset}"
  ]
}
"#;

    fn resolve(
        reference: &str,
        branch: &str,
        commit: &str,
        pins: &str,
    ) -> (Output, String, String) {
        let dir = tempdir("prebuilt-resolve");
        for (path, text) in [
            ("asked", ""),
            ("commit", commit),
            ("output", ""),
            ("cli/prebuilt/prebuilt.json", pins),
        ] {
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
            let (done, output, asked) = resolve("refs/heads/main", branch, "abc\n", PINS);
            dx_testing::assert_success(&done);
            assert_eq!(output, "commit=abc\nprebuilts=files\n");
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
    fn a_wrong_ref_a_wrong_branch_or_an_unclear_repository_fails() {
        let foreign = PINS.replace("/owner/", "/other/");
        let two = PINS.replace(
            "https://mirror/",
            "https://github.com/owner/more/releases/download/",
        );
        for (reference, branch, commit, pins, reason) in [
            ("refs/heads/topic", "topic", "abc\n", PINS, "--ref main"),
            ("refs/tags/main", "topic", "abc\n", PINS, "--ref main"),
            ("refs/heads/main", "main", "abc\n", PINS, "pull request"),
            (
                "refs/heads/main",
                "topic",
                "\n",
                PINS,
                "has no branch topic",
            ),
            ("refs/heads/main", "topic", "abc\n", &foreign, "release URL"),
            ("refs/heads/main", "topic", "abc\n", &two, "release URL"),
        ] {
            let (done, output, _asked) = resolve(reference, branch, commit, pins);
            dx_testing::assert_exit_code(&done, 1);
            let text = [done.stdout, done.stderr].concat();
            let printed = String::from_utf8_lossy(&text);
            assert!(printed.contains(reason), "{printed}");
            assert_eq!(output, "");
        }
    }

    #[test]
    fn the_checked_in_pins_name_the_prebuilt_repository() {
        let pins = dx_testing::read(&dx_testing::env_file("DX_PREBUILT_PINS"));
        let owned = pins.replace("github.com/devhusdk/", "github.com/owner/");
        let (done, output, _asked) = resolve("refs/heads/main", "topic", "abc\n", &owned);
        dx_testing::assert_success(&done);
        assert!(output.contains("prebuilts="), "{output}");
    }
}
