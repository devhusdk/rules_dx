#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;

    const PINNED: [&str; 6] = ["tools", "core", "cli", "rust", "cc", "deploy"];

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
        let done = command.run_output().expect("run check.sh");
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

    fn run_shard(
        shards: u32,
        shard: u32,
        env: &[(&str, &std::ffi::OsStr)],
    ) -> std::process::Output {
        let dir = dx_test_scratch::scratch("check-shards").unwrap();
        let root = dir.path();
        dx_testing::write(&root.join("BUILD.bazel"), "");
        dx_testing::write(
            &root.join(".bazelignore"),
            "# ignored\ne2e\nnode_modules\nnested/dir\n",
        );
        for top in PINNED
            .iter()
            .copied()
            .chain(["e2e", "docs", ".github", "zig", "ada", "lua", "perl", "d"])
        {
            dx_testing::write(&root.join(top).join("pkg/BUILD.bazel"), "");
        }
        dx_testing::write(&root.join("docs/notes/BUILD"), "");
        dx_testing::write(&root.join("empty/README.md"), "");
        for args in [&["init", "-q"][..], &["add", "-A"][..]] {
            let done = Command::new("git")
                .args(args)
                .current_dir(root)
                .env("PATH", env::var_os("PATH").unwrap_or_default())
                .env("HOME", root)
                .run_output()
                .expect("run git");
            assert!(
                done.status.success(),
                "{}",
                String::from_utf8_lossy(&done.stderr)
            );
        }
        Command::new("bash")
            .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
            .current_dir(root)
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("SCOPE", "//...")
            .env("CHECK_SHARDS", shards.to_string())
            .env("CHECK_SHARD", shard.to_string())
            .env("DX_CHECK_BIN", "echo")
            .envs(env.iter().copied())
            .run_output()
            .expect("run check.sh")
    }

    fn shard_runs(shards: u32, shard: u32) -> Vec<Vec<String>> {
        let done = run_shard(shards, shard, &[]);
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8(done.stdout)
            .expect("utf-8 output")
            .lines()
            .map(|line| line.split_whitespace().map(str::to_owned).collect())
            .collect()
    }

    fn shard_scopes(shards: u32, shard: u32) -> Vec<String> {
        shard_runs(shards, shard)[0]
            .iter()
            .skip(1)
            .take_while(|word| *word != "--")
            .cloned()
            .collect()
    }

    #[test]
    fn a_sharded_run_tests_the_scope_it_checks() {
        let whole = shard_runs(1, 0);
        assert_eq!(whole.len(), 1, "{whole:?}");
        assert_eq!(whole[0][..2], ["check", "//..."]);
        for shard in 0..4 {
            let runs = shard_runs(4, shard);
            let commands: Vec<&str> = runs.iter().map(|run| run[0].as_str()).collect();
            assert_eq!(commands, ["check", "test"], "shard {shard}");
            assert_eq!(runs[0][1..], runs[1][1..], "shard {shard}");
        }
    }

    #[test]
    fn a_sharded_run_reports_the_first_failure_after_both_phases() {
        let dir = dx_test_scratch::scratch("check-exit").unwrap();
        let fake = dir.path().join("dx");
        dx_testing::write(
            &fake,
            "#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"$DX_RECORD\"\ncase \"$1\" in\n  check) exit \"$CHECK_EXIT\" ;;\n  test) exit \"$TEST_EXIT\" ;;\nesac\n",
        );
        fs::set_permissions(&fake, Permissions::from_mode(0o755)).unwrap();
        for (check, test, expected) in [("0", "0", 0), ("0", "3", 3), ("5", "3", 5), ("5", "0", 5)]
        {
            let record = dir.path().join(format!("record-{check}-{test}"));
            let done = run_shard(
                4,
                0,
                &[
                    ("DX_CHECK_BIN", fake.as_os_str()),
                    ("DX_RECORD", record.as_os_str()),
                    ("CHECK_EXIT", check.as_ref()),
                    ("TEST_EXIT", test.as_ref()),
                ],
            );
            assert_eq!(
                done.status.code(),
                Some(expected),
                "check {check} test {test}"
            );
            assert_eq!(
                fs::read_to_string(&record).unwrap(),
                "check\ntest\n",
                "check {check} test {test}"
            );
        }
    }

    #[test]
    fn the_shards_together_check_every_package_once() {
        let mut expected: Vec<String> = PINNED
            .iter()
            .copied()
            .chain(["docs", ".github", "zig", "ada", "lua", "perl", "d"])
            .map(|top| format!("//{top}/..."))
            .collect();
        expected.push("//:all".to_owned());
        expected.sort();
        for shards in 1..=4 {
            let mut seen: Vec<String> = (0..shards)
                .flat_map(|shard| shard_scopes(shards, shard))
                .collect();
            seen.sort();
            if shards == 1 {
                assert_eq!(seen, ["//..."]);
                continue;
            }
            assert_eq!(seen, expected, "{shards} shards");
            assert!(
                (0..shards).all(|shard| !shard_scopes(shards, shard).is_empty()),
                "{shards} shards leave one empty"
            );
        }
    }

    #[test]
    fn sharding_only_splits_a_full_run_into_the_shards_that_exist() {
        for (scope, shards, shard) in [
            ("--affected", "2", "0"),
            ("//...", "5", "0"),
            ("//...", "2", "2"),
        ] {
            let done = Command::new("bash")
                .arg(dx_testing::env_file("DX_CHECK_SCRIPT"))
                .env_clear()
                .env("PATH", env::var_os("PATH").unwrap_or_default())
                .env("SCOPE", scope)
                .env("CHECK_SHARDS", shards)
                .env("CHECK_SHARD", shard)
                .env("DX_CHECK_BIN", "echo")
                .run_output()
                .expect("run check.sh");
            assert_eq!(done.status.code(), Some(2i32), "{scope} {shards} {shard}");
        }
    }
}
