#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Checks check flags.

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;

    const RECORDER: &str = "#!/bin/sh\n{\n  printf 'launcher\\n'\n  for word in $DX_LAUNCHER_BAZEL_FLAGS; do printf '%s\\n' \"$word\"; done\n  printf 'check\\n'\n  after=\n  for arg in \"$@\"; do\n    if [ -n \"$after\" ]; then printf '%s\\n' \"$arg\"; fi\n    if [ \"$arg\" = -- ]; then after=1; fi\n  done\n} > \"$DX_RECORD\"\n";

    struct Recorded {
        check: Vec<String>,
        launcher: Vec<String>,
    }

    fn record(env: &[(&str, &str)]) -> Recorded {
        let dir = dx_test_scratch::scratch("check-flags").unwrap();
        let recorder = dir.path().join("dx");
        let record = dir.path().join("record");
        dx_testing::write(&recorder, RECORDER);
        fs::set_permissions(&recorder, Permissions::from_mode(0o755))
            .expect("make the recorder executable");
        let mut command = Command::new("bash");
        let _unused = command
            .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("DX_RECORD", &record);
        for &(key, value) in env {
            let _with_env = command.env(key, value);
        }
        let script = recorder.to_str().expect("utf-8 path").to_owned();
        let _with_bin = command.env("DX_CHECK_BIN", script);
        let done = command.output().expect("run check.sh");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let text = dx_testing::read(&record);
        let mut lines = Recorded {
            check: Vec::new(),
            launcher: Vec::new(),
        };
        let mut into_check = false;
        for line in text.lines() {
            match line {
                "launcher" => {}
                "check" => into_check = true,
                word if into_check => lines.check.push(word.to_owned()),
                word => lines.launcher.push(word.to_owned()),
            }
        }
        lines
    }

    fn is_selection(word: &str) -> bool {
        [
            "--test_tag_filters=",
            "--build_tag_filters=",
            "--keep_going",
        ]
        .iter()
        .any(|prefix| word.starts_with(prefix))
    }

    #[test]
    fn bootstrap_build_uses_the_build_flags_of_the_check() {
        let cases: &[&[(&str, &str)]] = &[
            &[],
            &[
                ("BAZEL_CONFIG", "--config=ci"),
                (
                    "BB_ARGS",
                    "--credential_helper=remote.buildbuddy.io=/tmp/helper.sh",
                ),
                (
                    "TESTS",
                    "--test_tag_filters=-audit --build_tag_filters=-resources:nested_bazel:1",
                ),
                ("SCOPE", "--affected --base=HEAD^1"),
            ],
            &[
                ("BAZEL_CONFIG", "--config=ci --config=ci-pr"),
                ("TESTS", "--test_tag_filters=-audit"),
            ],
        ];
        for env in cases {
            let recorded = record(env);
            let (shared, own) = recorded
                .launcher
                .split_at(recorded.launcher.len() - dx_process::BAZEL_SETTINGS.len());
            assert_eq!(own, dx_process::BAZEL_SETTINGS, "{env:?}");
            let (build, selection) = recorded.check.split_at(shared.len());
            assert_eq!(shared, build, "{env:?}");
            assert!(selection.iter().all(|word| is_selection(word)), "{env:?}");
            for flag in [
                "--lockfile_mode=error",
                "--allow_analysis_cache_discard=false",
            ] {
                assert!(recorded.launcher.iter().any(|word| word == flag), "{env:?}");
                assert!(recorded.check.iter().any(|word| word == flag), "{env:?}");
            }
        }
    }

    #[test]
    fn config_flags_reach_the_bootstrap_build() {
        let recorded = record(&[("BAZEL_CONFIG", "--config=ci"), ("SCOPE", "--affected")]);
        assert!(recorded.launcher.iter().any(|word| word == "--config=ci"));
    }

    fn push_base(runs: &str, gh_exit: u8) -> (bool, String) {
        let dir = dx_test_scratch::scratch("push-base").unwrap();
        let listing = dir.path().join("runs");
        dx_testing::write(&listing, runs);
        let gh = dir.path().join("gh");
        dx_testing::write(
            &gh,
            &format!("#!/bin/sh\ncat '{}'\nexit {gh_exit}\n", listing.display()),
        );
        fs::set_permissions(&gh, Permissions::from_mode(0o755)).expect("make gh executable");
        let path = format!(
            "{}:{}",
            dir.path().display(),
            env::var("PATH").unwrap_or_default()
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_PUSH_BASE_SCRIPT"))
            .env_clear()
            .env("PATH", path)
            .env("GITHUB_REPOSITORY", "owner/repo")
            .env("GITHUB_REF_NAME", "main")
            .env(
                "GITHUB_WORKFLOW_REF",
                "owner/repo/.github/workflows/ci.yml@refs/heads/main",
            )
            .env("GITHUB_RUN_ID", "500")
            .output()
            .expect("run push_base.sh");
        (
            done.status.success(),
            String::from_utf8_lossy(&done.stdout).into_owned(),
        )
    }

    #[test]
    fn push_base_skips_cancelled_runs_so_their_commits_get_checked() {
        let runs = "499 cancelled c499\n498 cancelled c498\n497 failure c497\n496 success c496\n";
        assert_eq!(push_base(runs, 0), (true, "sha=c497\n".to_owned()));
    }

    #[test]
    fn push_base_ignores_runs_newer_than_this_one() {
        let runs = "501 success c501\n500 success c500\n499 success c499\n";
        assert_eq!(push_base(runs, 0), (true, "sha=c499\n".to_owned()));
    }

    #[test]
    fn push_base_is_empty_when_no_finished_run_checked_anything() {
        for runs in ["", "499 cancelled c499\n"] {
            assert_eq!(push_base(runs, 0), (true, String::new()), "{runs:?}");
        }
    }

    #[test]
    fn push_base_fails_when_the_run_listing_fails() {
        assert!(!push_base("499 success c499\n", 1).0);
    }
}
