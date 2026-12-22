#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use serde_json::Value;
    use std::collections::BTreeSet;
    use std::env;
    use std::fs;
    use std::process::Command;

    const RECORDER: &str = "#!/bin/sh\n{\n  printf 'stop_at %s\\n' \"${DX_STOP_AT-unset}\"\n  after=\n  for arg in \"$@\"; do\n    if [ -n \"$after\" ]; then printf '%s\\n' \"$arg\"; fi\n    if [ \"$arg\" = -- ]; then after=1; fi\n  done\n} > \"$DX_RECORD\"\n";

    const JOB_ENVS: [&[(&str, &str)]; 2] = [
        &[],
        &[
            ("BAZEL_CONFIG", "--config=ci"),
            (
                "BB_ARGS",
                "--credential_helper=remote.buildbuddy.io=/tmp/helper.sh",
            ),
        ],
    ];

    struct Recorded {
        check: Vec<String>,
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
        let mut lines = text.lines();
        let stop_at = lines.next().expect("stop_at line").to_owned();
        Recorded {
            check: lines.map(str::to_owned).collect(),
            stop_at,
        }
    }

    fn is_selection(word: &str) -> bool {
        ["--test_tag_filters=", "--keep_going"].contains(&word)
    }

    fn configuration(env: &[(&str, &str)]) -> BTreeSet<String> {
        record(env)
            .check
            .into_iter()
            .filter(|word| !is_selection(word))
            .chain(dx_process::BAZEL_SETTINGS.map(str::to_owned))
            .collect()
    }

    fn ci_step(name: &str) -> String {
        ci_workflow::steps(".github/workflows/ci.yml", "check")
            .expect("check steps")
            .iter()
            .find(|step| step.get("name").and_then(Value::as_str) == Some(name))
            .and_then(|step| step.get("run")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| panic!("no step {name}"))
    }

    #[test]
    fn the_analysis_step_configures_every_target_as_the_check_does() {
        let dir = dx_test_scratch::tempdir("check-analyse");
        let step = dir.path().join("step.sh");
        fs::write(&step, ci_step("Analyse every target")).expect("write the step");
        let bazel = dir.path().join("bazel");
        dx_testing::shell_script(&bazel, "printf '%s\\n' \"$@\" > \"$DX_RECORD\"\n");
        let calls = dir.path().join("record");
        for env in JOB_ENVS {
            let done = Command::new("bash")
                .arg(&step)
                .env_clear()
                .env("PATH", env::var_os("PATH").unwrap_or_default())
                .env("BAZEL_BIN", &bazel)
                .env("DX_RECORD", &calls)
                .envs(env.iter().copied())
                .run_output()
                .expect("run the step");
            dx_testing::assert_success(&done);
            let mut wanted = configuration(env);
            wanted.extend(["build", "--nobuild", "--keep_going", "//..."].map(str::to_owned));
            let analysed: BTreeSet<String> = dx_testing::read(&calls)
                .lines()
                .map(str::to_owned)
                .collect();
            assert_eq!(analysed, wanted, "{env:?}");
        }
    }

    #[test]
    fn the_check_forwards_its_build_flags_before_selecting_every_test() {
        let cases: &[&[(&str, &str)]] = &[
            &[],
            &[
                ("BAZEL_CONFIG", "--config=ci"),
                (
                    "BB_ARGS",
                    "--credential_helper=remote.buildbuddy.io=/tmp/helper.sh",
                ),
                ("SCOPE", "--output=json"),
            ],
            &[("BAZEL_CONFIG", "--config=ci --config=ci-pr")],
        ];
        for env in cases {
            let check = record(env).check;
            let at = check
                .iter()
                .position(|word| is_selection(word))
                .unwrap_or(check.len());
            let (build, selection) = check.split_at(at);
            assert_eq!(
                selection,
                ["--test_tag_filters=", "--keep_going"],
                "{env:?}"
            );
            for flag in [
                "--lockfile_mode=error",
                "--allow_analysis_cache_discard=false",
                "--//config:cross_tests",
            ] {
                assert!(build.iter().any(|word| word == flag), "{env:?}");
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
    fn config_flags_reach_the_check() {
        let recorded = record(&[("BAZEL_CONFIG", "--config=ci"), ("SCOPE", "--output=json")]);
        assert!(recorded.check.iter().any(|word| word == "--config=ci"));
    }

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
                "shift\nprintf '%s\\n' \"$@\" > '{calls}'\nln -s '{out}' bazel-bin\n",
                calls = calls.display(),
                out = out.display()
            ),
        );
        let mut command = Command::new("bash");
        let _unused = command
            .arg(dx_testing::env_file("DX_BUILD_DX_SH"))
            .current_dir(work)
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
    fn the_prebuilt_distdir_runs_the_release_tool_of_the_dx_build() {
        let dir = dx_test_scratch::tempdir("check-build-dx-distdir");
        let work = dir.path();
        let out = work.join("out");
        fs::create_dir_all(out.join("cli/cli")).expect("out dir");
        fs::write(out.join("cli/cli/dx"), "dx").expect("dx");
        fs::create_dir_all(out.join("tools/prebuilt")).expect("release dir");
        let ran = work.join("ran");
        dx_testing::executable_script(
            &out.join("tools/prebuilt/release"),
            &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", ran.display()),
        );
        let calls = work.join("calls");
        dx_testing::shell_script(
            &work.join("bazel"),
            &format!(
                "shift\nprintf '%s\\n' \"$@\" > '{calls}'\nln -s '{out}' bazel-bin\n",
                calls = calls.display(),
                out = out.display()
            ),
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_BUILD_DX_SH"))
            .current_dir(work)
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("BAZEL_BIN", work.join("bazel"))
            .env("RUNNER_TEMP", work)
            .env("GITHUB_PATH", work.join("github_path"))
            .env("GITHUB_REPOSITORY", "owner/repo")
            .env("DX_PREBUILT_DISTDIR", "true")
            .run_output()
            .expect("run build_dx.sh");
        dx_testing::assert_success(&done);
        let built = dx_testing::read(&calls);
        let targets: Vec<&str> = built
            .lines()
            .filter(|word| word.starts_with("//"))
            .collect();
        assert_eq!(targets, ["//cli/cli:dx", "//tools/prebuilt:release"]);
        let distdir = work.join("dx-prebuilt-distdir");
        assert_eq!(
            dx_testing::read(&ran).lines().collect::<Vec<_>>(),
            [
                "distdir",
                "--repo",
                "owner/repo",
                "--dir",
                &distdir.display().to_string(),
                "--rc",
                "user.bazelrc"
            ]
        );
    }

    #[test]
    fn the_ci_dx_build_configures_what_the_check_configures() {
        let action =
            ci_workflow::document(".github/actions/setup-check/action.yml").expect("action parses");
        let extra = action
            .pointer("/runs")
            .map(ci_workflow::steps_of)
            .unwrap_or_default()
            .iter()
            .find_map(|step| step.pointer("/with/build-dx-flags").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        for env in JOB_ENVS {
            let mut check = configuration(env);
            let _lockfile = check.remove("--lockfile_mode=error");
            let built: BTreeSet<String> = build_dx_flags(env, &extra).into_iter().collect();
            assert_eq!(built, check, "{env:?}");
        }
    }

    #[test]
    fn cancelling_the_ci_step_stops_dx() {
        let dir = dx_test_scratch::tempdir("check-cancel");
        let script = dir.path().join("step.sh");
        fs::write(&script, ci_step("dx check")).expect("write the step");
        let dx = dir.path().join("dx");
        dx_testing::executable_script(
            &dx,
            "#!/bin/sh\nsleep 30 &\ntrap 'kill $!; echo stopped > \"$DX_RECORD\"; exit 130' INT\nkill -INT \"$DX_STEP_PID\"\nwait\n",
        );
        for watched in ["", dir.path().to_str().expect("utf-8 path")] {
            let record = dir.path().join("record");
            fs::write(&record, "").expect("clear the record");
            let done = Command::new("bash")
                .args([
                    "-c",
                    "export DX_STEP_PID=$$; exec bash --noprofile --norc -e -o pipefail \"$0\"",
                ])
                .arg(&script)
                .env_clear()
                .env("PATH", env::var_os("PATH").unwrap_or_default())
                .env("DX_CHECK_BIN", &dx)
                .env("DX_DISK_WATCH_PATHS", watched)
                .env("DX_RECORD", &record)
                .run_output()
                .expect("run the step");
            assert_eq!(done.status.code(), Some(130), "{watched:?}: {done:?}");
            assert_eq!(dx_testing::read(&record), "stopped\n", "{watched:?}");
        }
    }
}
