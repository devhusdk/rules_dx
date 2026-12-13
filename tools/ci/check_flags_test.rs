#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::process::Command;

    const RECORDER: &str = "#!/bin/sh\n{\n  printf 'launcher\\n'\n  for word in $DX_LAUNCHER_BAZEL_FLAGS; do printf '%s\\n' \"$word\"; done\n  printf 'check\\n'\n  after=\n  for arg in \"$@\"; do\n    if [ -n \"$after\" ]; then printf '%s\\n' \"$arg\"; fi\n    if [ \"$arg\" = -- ]; then after=1; fi\n  done\n} > \"$DX_RECORD\"\n";

    struct Recorded {
        check: Vec<String>,
        launcher: Vec<String>,
    }

    fn record(env: &[(&str, &str)]) -> Recorded {
        let dir = dx_test_scratch::tempdir("check-flags");
        let recorder = dir.path().join("dx");
        let record = dir.path().join("record");
        dx_testing::executable_script(&recorder, RECORDER);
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
        let done = command.run_output().expect("run check.sh");
        dx_testing::assert_success(&done);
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
                ("SCOPE", "--affected"),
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
                "--//config:cross_tests",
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

    #[test]
    fn prebuild_builds_each_target_in_order_with_the_flags_of_the_check() {
        let dir = dx_test_scratch::tempdir("check-prebuild");
        let recorder = dir.path().join("dx");
        let record = dir.path().join("record");
        dx_testing::executable_script(
            &recorder,
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$DX_RECORD\"\n",
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
            .args(["--prebuild", "//a:one", "//b:two"])
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("DX_RECORD", &record)
            .env("DX_CHECK_BIN", &recorder)
            .env("BAZEL_CONFIG", "--config=ci")
            .env("SCOPE", "--affected")
            .run_output()
            .expect("run check.sh");
        dx_testing::assert_success(&done);
        let flags = "--lockfile_mode=error --allow_analysis_cache_discard=false --//config:cross_tests --config=ci";
        assert_eq!(
            dx_testing::read(&record),
            format!("build //a:one -- {flags}\nbuild //b:two -- {flags}\n")
        );
    }

    #[test]
    fn nested_consumer_tests_get_the_cache_flags_but_never_the_key() {
        let dir = dx_test_scratch::tempdir("check-e2e-flags");
        let recorder = dir.path().join("dx");
        let record = dir.path().join("record");
        dx_testing::executable_script(
            &recorder,
            "#!/bin/sh\nprintf '%s\\n' \"$DX_NESTED_BAZEL_FLAGS\" > \"$DX_RECORD\"\n",
        );
        let flags = "--remote_cache=grpcs://remote.buildbuddy.io --credential_helper=remote.buildbuddy.io=/tmp/helper.sh";
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("DX_RECORD", &record)
            .env("DX_CHECK_BIN", &recorder)
            .env("BAZEL_CONFIG", "--config=ci")
            .env("BB_ARGS", flags)
            .env("BUILDBUDDY_API_KEY", "k3y")
            .run_output()
            .expect("run check.sh");
        dx_testing::assert_success(&done);
        assert_eq!(dx_testing::read(&record), format!("{flags}\n"));
    }

    struct Shadow {
        code: Option<i32>,
        report: String,
        stdout: String,
        summary: String,
    }

    fn shadow_run(events: &str, exit: i32) -> Shadow {
        let dir = dx_test_scratch::tempdir("check-shadow");
        let recorder = dir.path().join("dx");
        let report = dir.path().join("out").join("shadow.json");
        let summary = dir.path().join("summary");
        dx_testing::executable_script(
            &recorder,
            &format!("#!/bin/sh\ncat <<'EVENTS'\n{events}EVENTS\nexit {exit}\n"),
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("DX_CHECK_BIN", &recorder)
            .env("DX_SHADOW_REPORT", &report)
            .env("GITHUB_STEP_SUMMARY", &summary)
            .env("SCOPE", "--affected --shadow --output=json")
            .run_output()
            .expect("run check.sh");
        Shadow {
            code: done.status.code(),
            report: dx_testing::read(&report),
            stdout: String::from_utf8_lossy(&done.stdout).into_owned(),
            summary: dx_testing::read(&summary),
        }
    }

    #[test]
    fn a_shadow_run_keeps_the_report_and_prints_the_selection_and_misses() {
        let run = shadow_run(
            concat!(
                "{\"event\":\"command_started\",\"affected\":{\"tests\":[\"//a:t\",\"//b:t\"]}}\n",
                "{\"event\":\"command_finished\",\"results_complete\":true,\"tests\":{\"passed\":5,\"failed\":1,\"cached\":2,\"no_cases\":0,\"skipped\":1},\"shadow\":{\"selected\":2,\"missed\":[{\"target\":\"//c:t\",\"outcome\":\"failed\"}]}}\n",
            ),
            3,
        );
        assert_eq!(run.code, Some(3));
        let line = "affected shadow: selected 2 of 7 tests, misses 1\n";
        assert!(run.stdout.ends_with(line));
        assert_eq!(run.summary, line);
        assert!(run.report.contains("command_finished"));
    }

    #[test]
    fn a_shadow_run_with_incomplete_results_reports_no_comparison() {
        let run = shadow_run(
            concat!(
                "{\"event\":\"command_started\",\"affected\":{\"tests\":[\"//a:t\",\"//b:t\"]}}\n",
                "{\"event\":\"command_finished\",\"results_complete\":false,\"shadow\":{\"selected\":2,\"missed\":[]}}\n",
            ),
            37,
        );
        assert_eq!(run.code, Some(37));
        let line =
            "affected shadow: comparison skipped: run results incomplete, selected 2 tests\n";
        assert!(run.stdout.ends_with(line));
        assert_eq!(run.summary, line);
        assert!(!run.stdout.contains("misses 0"));
    }

    #[test]
    fn a_run_without_shadow_writes_no_report() {
        let dir = dx_test_scratch::tempdir("check-no-shadow");
        let report = dir.path().join("shadow.json");
        let recorded = record(&[
            ("SCOPE", "--affected"),
            ("DX_SHADOW_REPORT", report.to_str().expect("utf-8 path")),
        ]);
        assert!(recorded.check.iter().any(|word| word == "--keep_going"));
        assert!(!report.exists());
    }
}
