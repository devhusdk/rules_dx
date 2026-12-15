#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use serde_json::Value;
    use std::collections::BTreeSet;
    use std::env;
    use std::fs;
    use std::process::Command;

    const RECORDER: &str = "#!/bin/sh\n{\n  printf 'stop_at %s\\n' \"${DX_STOP_AT-unset}\"\n  printf 'launcher\\n'\n  for word in $DX_LAUNCHER_BAZEL_FLAGS; do printf '%s\\n' \"$word\"; done\n  printf 'check\\n'\n  after=\n  for arg in \"$@\"; do\n    if [ -n \"$after\" ]; then printf '%s\\n' \"$arg\"; fi\n    if [ \"$arg\" = -- ]; then after=1; fi\n  done\n} > \"$DX_RECORD\"\n";

    struct Recorded {
        check: Vec<String>,
        launcher: Vec<String>,
        stop_at: String,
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
            stop_at: String::new(),
        };
        let mut into_check = false;
        for line in text.lines() {
            match line {
                "launcher" => {}
                stop if stop.starts_with("stop_at ") => {
                    stop.clone_into(&mut lines.stop_at);
                }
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
    fn the_check_stops_five_minutes_before_the_job_timeout() {
        let started = record(&[
            ("DX_JOB_STARTED", "1000000"),
            ("DX_JOB_TIMEOUT_MINUTES", "50"),
        ]);
        assert_eq!(started.stop_at, "stop_at 1002700");
        for env in [
            &[][..],
            &[("DX_JOB_STARTED", "1000000")][..],
            &[("DX_JOB_TIMEOUT_MINUTES", "50")][..],
        ] {
            assert_eq!(record(env).stop_at, "stop_at unset", "{env:?}");
        }
    }

    #[test]
    fn config_flags_reach_the_bootstrap_build() {
        let recorded = record(&[("BAZEL_CONFIG", "--config=ci"), ("SCOPE", "--affected")]);
        assert!(recorded.launcher.iter().any(|word| word == "--config=ci"));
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

    /// The flags `build_dx.sh` hands `bazel build //cli/cli:dx` under `env`.
    fn build_dx_flags(env: &[(&str, &str)], extra: &str) -> Vec<String> {
        let dir = dx_test_scratch::tempdir("check-build-dx");
        let work = dir.path();
        let out = work.join("out");
        fs::create_dir_all(out.join("cli/cli")).expect("out dir");
        fs::write(out.join("cli/cli/dx"), "dx").expect("dx");
        let calls = work.join("calls");
        dx_testing::shell_script(
            &work.join("bazel"),
            &format!(
                "case \"$1\" in\n  build) shift; printf '%s\\n' \"$@\" > '{calls}' ;;\n  info) echo '{out}' ;;\nesac\n",
                calls = calls.display(),
                out = out.display()
            ),
        );
        let mut command = Command::new("bash");
        let _unused = command
            .arg(dx_testing::env_file("DX_BUILD_DX_SH"))
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("BAZEL_BIN", work.join("bazel"))
            .env("RUNNER_TEMP", work)
            .env("GITHUB_PATH", work.join("github_path"))
            .env("DX_BUILD_DX_FLAGS", extra);
        for &(key, value) in env {
            let _with_env = command.env(key, value);
        }
        let done = command.run_output().expect("run build_dx.sh");
        dx_testing::assert_success(&done);
        dx_testing::read(&calls)
            .lines()
            .filter(|&word| word != "//cli/cli:dx")
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn the_ci_dx_build_configures_what_the_check_configures() {
        let job = ci_workflow::job(".github/workflows/ci.yml", "check").expect("the check job");
        let extra = ci_workflow::steps_of(&job)
            .iter()
            .find_map(|step| step.pointer("/with/build-dx-flags").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        // Without a remote cache key BAZEL_CONFIG is empty, and only
        // build-dx-flags gives the dx build what check.sh adds on its own.
        let cases: &[&[(&str, &str)]] = &[
            &[],
            &[
                ("BAZEL_CONFIG", "--config=ci"),
                (
                    "BB_ARGS",
                    "--credential_helper=remote.buildbuddy.io=/tmp/helper.sh",
                ),
            ],
        ];
        for env in cases {
            // dx check runs with --allow_analysis_cache_discard=false, so a
            // build option the dx build lacks fails the check. The lockfile
            // mode is not a build option, and a stale lock should fail in dx
            // check, which names the fix, not in setup.
            let check: BTreeSet<String> = record(env)
                .launcher
                .into_iter()
                .filter(|word| word != "--lockfile_mode=error")
                .collect();
            let built: BTreeSet<String> = build_dx_flags(env, &extra).into_iter().collect();
            assert_eq!(built, check, "{env:?}");
        }
    }
}
