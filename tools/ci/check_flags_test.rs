#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Checks check flags.

#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use std::env;
    use std::fs;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;

    const RECORDER: &str = "#!/bin/sh\n{\n  printf 'launcher\\n'\n  for word in $DX_LAUNCHER_BAZEL_FLAGS; do printf '%s\\n' \"$word\"; done\n  printf 'check\\n'\n  after=\n  for arg in \"$@\"; do\n    if [ -n \"$after\" ]; then printf '%s\\n' \"$arg\"; fi\n    if [ \"$arg\" = -- ]; then after=1; fi\n  done\n} > \"$DX_RECORD\"\n";

    struct Listing<'listing> {
        behind: u32,
        gh_exit: u8,
        runs: &'listing str,
        unfinished: &'listing [(&'listing str, u32)],
    }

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

    fn push_base(listing: &Listing<'_>) -> (bool, String) {
        let dir = dx_test_scratch::scratch("push-base").unwrap();
        let mut unfinished = String::new();
        for &(id, count) in listing.unfinished {
            writeln!(unfinished, "*/runs/{id}/jobs*) echo {count};;").unwrap();
        }
        let gh = dir.path().join("gh");
        dx_testing::write(
            &gh,
            &format!(
                "#!/bin/sh\ncase \"$2\" in\n{unfinished}*/jobs*) echo 0;;\n*/compare/*) echo {behind};;\n*) printf '%s' '{runs}';;\nesac\nexit {gh_exit}\n",
                behind = listing.behind,
                runs = listing.runs,
                gh_exit = listing.gh_exit,
            ),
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
            .env("GITHUB_SHA", "head")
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

    fn runs_only(runs: &str) -> Listing<'_> {
        Listing {
            runs,
            unfinished: &[],
            behind: 1,
            gh_exit: 0,
        }
    }

    #[test]
    fn push_base_skips_cancelled_runs_so_their_commits_get_checked() {
        let runs = "499 cancelled c499\n498 cancelled c498\n497 failure c497\n496 success c496\n";
        assert_eq!(push_base(&runs_only(runs)), (true, "sha=c497\n".to_owned()));
    }

    #[test]
    fn push_base_skips_a_failed_run_whose_jobs_timed_out() {
        let runs = "499 failure c499\n498 failure c498\n497 success c497\n";
        let listing = Listing {
            unfinished: &[("499", 2), ("498", 0)],
            ..runs_only(runs)
        };
        assert_eq!(push_base(&listing), (true, "sha=c498\n".to_owned()));
    }

    #[test]
    fn push_base_is_empty_when_the_window_exceeds_the_cap() {
        for (behind, want) in [(50, "sha=c499\n"), (51, "")] {
            let listing = Listing {
                behind,
                ..runs_only("499 success c499\n")
            };
            assert_eq!(push_base(&listing), (true, want.to_owned()), "{behind}");
        }
    }

    #[test]
    fn push_base_ignores_runs_newer_than_this_one() {
        let runs = "501 success c501\n500 success c500\n499 success c499\n";
        assert_eq!(push_base(&runs_only(runs)), (true, "sha=c499\n".to_owned()));
    }

    #[test]
    fn push_base_is_empty_when_no_finished_run_checked_anything() {
        for runs in ["", "499 cancelled c499\n"] {
            assert_eq!(push_base(&runs_only(runs)), (true, String::new()), "{runs:?}");
        }
    }

    #[test]
    fn push_base_fails_when_the_run_listing_fails() {
        let listing = Listing {
            gh_exit: 1,
            ..runs_only("499 success c499\n")
        };
        assert!(!push_base(&listing).0);
    }

    /// Runs the trim script against a fake `gh`: `queue` lists the unfinished runs, `started` maps a run to its
    /// started `check` jobs. Returns the ids the script cancelled.
    fn trimmed(queue: &str, started: &[(&str, u32)]) -> Vec<String> {
        let dir = dx_test_scratch::scratch("trim-main-queue").unwrap();
        let cancelled = dir.path().join("cancelled");
        let mut jobs = String::new();
        for &(id, count) in started {
            writeln!(jobs, "*/runs/{id}/jobs*) echo {count};;").unwrap();
        }
        let gh = dir.path().join("gh");
        dx_testing::write(
            &gh,
            &format!(
                "#!/bin/sh\nif [ \"$1\" = run ]; then echo \"$3\" >> '{cancelled}'; exit 0; fi\ncase \"$2\" in\n{jobs}*/jobs*) echo 0;;\n*) printf '%s' '{queue}';;\nesac\n",
                cancelled = cancelled.display(),
            ),
        );
        fs::set_permissions(&gh, Permissions::from_mode(0o755)).expect("make gh executable");
        let path = format!(
            "{}:{}",
            dir.path().display(),
            env::var("PATH").unwrap_or_default()
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_TRIM_MAIN_QUEUE_SCRIPT"))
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
            .expect("run trim_main_queue.sh");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        fs::read_to_string(&cancelled)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn the_trim_keeps_the_oldest_waiting_run_and_cancels_the_rest() {
        assert_eq!(trimmed("497\n498\n499\n500\n", &[]), ["498", "499"]);
    }

    #[test]
    fn the_trim_never_touches_a_run_with_a_check_job_started() {
        assert_eq!(
            trimmed("495\n497\n498\n499\n", &[("495", 2), ("497", 0)]),
            ["498", "499"]
        );
    }

    #[test]
    fn the_trim_leaves_newer_runs_and_a_lone_waiting_run_alone() {
        let none: [&str; 0] = [];
        assert_eq!(trimmed("499\n500\n501\n502\n", &[]), none);
        assert_eq!(trimmed("", &[]), none);
    }
}
