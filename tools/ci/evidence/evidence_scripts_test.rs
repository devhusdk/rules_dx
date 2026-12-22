#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const RECORD: &str = "for word in \"$@\"; do printf '%s ' \"$word\"; done >> \"$DX_CALLS\"\necho >> \"$DX_CALLS\"\n";
    const PASS: &str = "";

    struct Harness {
        scratch: TempDir,
    }

    impl Harness {
        fn new(tool: &str, answers: &str) -> Self {
            let scratch = dx_test_scratch::tempdir("evidence-scripts");
            let work = scratch.path();
            dx_testing::shell_script(&work.join("bin").join(tool), &format!("{RECORD}{answers}"));
            dx_test_scratch::write_file(work, "calls", "");
            Self { scratch }
        }

        fn work(&self) -> &Path {
            self.scratch.path()
        }

        fn run(&self, script: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
            Command::new("bash")
                .arg(dx_testing::env_file(script))
                .args(args)
                .current_dir(self.work())
                .env_clear()
                .env(
                    "PATH",
                    format!("{}:/usr/bin:/bin", self.work().join("bin").display()),
                )
                .env("DX_CALLS", self.work().join("calls"))
                .env("RUNNER_TEMP", self.work())
                .env("GITHUB_REPOSITORY", "owner/repo")
                .env("GITHUB_RUN_ID", "42")
                .env("GITHUB_SERVER_URL", "https://github.example")
                .env("GITHUB_SHA", "abc123")
                .envs(env.iter().copied())
                .run_output()
                .unwrap_or_else(|error| panic!("run {script}: {error}"))
        }

        fn read(&self, path: &str) -> String {
            dx_testing::read(&self.work().join(path))
        }

        fn calls(&self) -> Vec<String> {
            self.read("calls")
                .lines()
                .map(|line| line.trim_end().to_owned())
                .collect()
        }
    }

    fn posted(state: &str, context: &str, description: &str) -> String {
        format!(
            "api repos/owner/repo/statuses/abc123 -f state={state} -f context=evidence/{context} -f target_url=https://github.example/owner/repo/actions/runs/42 -f description={description}"
        )
    }

    #[test]
    fn pending_posts_one_status_for_each_valid_platform() {
        let harness = Harness::new("gh", PASS);
        let done = harness.run(
            "DX_POST_STATUS_SH",
            &["pending"],
            &[
                ("DX_PLATFORMS", "linux_x86_64 Bad;Name macos_arm64"),
                ("DX_SCOPE", "//a/... //b:c"),
                ("DX_TASK", "test"),
            ],
        );
        dx_testing::assert_success(&done);
        assert_eq!(
            harness.calls(),
            ["linux_x86_64", "macos_arm64"].map(|platform| posted(
                "pending",
                &format!("{platform}/test/__a_...___b_c"),
                "test //a/... //b:c"
            ))
        );
    }

    #[test]
    fn final_posts_the_conclusion_of_each_platform_job() {
        let harness = Harness::new(
            "gh",
            "case \"$2\" in\n  */jobs) printf '%s\\n' 'evidence (linux_x86_64)=success' 'evidence (macos_arm64)=failure' 'evidence (windows_x86_64)=cancelled' ;;\nesac\n",
        );
        let done = harness.run(
            "DX_POST_STATUS_SH",
            &["final"],
            &[
                (
                    "DX_PLATFORMS",
                    "linux_x86_64 macos_arm64 windows_x86_64 linux_arm64",
                ),
                ("DX_SCOPE", "//a"),
                ("DX_STATUS_SUFFIX", "/windows-symlinks-off"),
                ("DX_TASK", "build"),
            ],
        );
        dx_testing::assert_success(&done);
        let expected = [
            ("linux_x86_64", "success", "evidence passed"),
            ("macos_arm64", "failure", "evidence failed"),
            ("windows_x86_64", "error", "run ended without a result"),
            ("linux_arm64", "error", "run ended without a result"),
        ]
        .map(|(platform, state, description)| {
            posted(
                state,
                &format!("{platform}/build/__a/windows-symlinks-off"),
                description,
            )
        });
        assert_eq!(harness.calls().get(1..), Some(&expected[..]));
    }

    #[test]
    fn a_refused_status_fails_the_step() {
        let harness = Harness::new("gh", "exit 1\n");
        let done = harness.run(
            "DX_POST_STATUS_SH",
            &["pending"],
            &[
                ("DX_PLATFORMS", "linux_x86_64"),
                ("DX_SCOPE", "//a"),
                ("DX_TASK", "test"),
            ],
        );
        assert_eq!(done.status.code(), Some(1i32));
    }

    fn dispatch(harness: &Harness, body: &str, is_pr: &str) -> Output {
        harness.run(
            "DX_DISPATCH_SH",
            &[],
            &[
                ("DX_BODY", body),
                ("DX_DEFAULT_BRANCH", "main"),
                ("DX_IS_PR", is_pr),
                ("DX_NUMBER", "7"),
            ],
        )
    }

    const DISPATCHING: &str = "case \"$1 $2 $*\" in\n  'pr view '*) echo \"feature\" ;;\n  'run list '*first*) echo https://github.example/run/1 ;;\n  'run list '*) echo '[1,2]' ;;\nesac\n";

    fn dispatched(harness: &Harness) -> String {
        harness
            .calls()
            .into_iter()
            .find(|call| call.starts_with("workflow run"))
            .expect("a dispatch")
    }

    #[test]
    fn a_comment_dispatches_its_first_line_on_the_pull_request_branch() {
        let harness = Harness::new("gh", DISPATCHING);
        dx_test_scratch::write_file(harness.work(), "globbed", "");
        let done = dispatch(
            &harness,
            "/evidence platforms=[\"linux_x86_64\"] scope=//a/... * flags=--x --y\r\ntask=build",
            "true",
        );
        dx_testing::assert_success(&done);
        let call = dispatched(&harness);
        let (inputs, key) = call
            .split_once(" -f concurrency_key=")
            .expect("a concurrency key");
        assert_eq!(
            inputs,
            "workflow run evidence.yml --ref feature -f platforms=[\"linux_x86_64\"] -f scope=//a/... * -f flags=--x --y"
        );
        assert_eq!(key.len(), 64, "{key}");
        assert_eq!(
            harness.calls().last().map(String::as_str),
            Some(
                "issue comment 7 --body Evidence started on `feature`: https://github.example/run/1"
            )
        );
    }

    #[test]
    fn a_comment_on_an_issue_runs_on_the_default_branch() {
        let harness = Harness::new("gh", DISPATCHING);
        dx_testing::assert_success(&dispatch(&harness, "/evidence task=test", "false"));
        assert!(
            dispatched(&harness).starts_with("workflow run evidence.yml --ref main -f task=test ")
        );
    }

    #[test]
    fn a_comment_that_cannot_run_gets_a_reply_and_no_dispatch() {
        let cases = [
            (PASS, "/evidence task=test", "true", "needs a pull request"),
            (DISPATCHING, "/evidence task=test nope", "false", "'nope'"),
            (DISPATCHING, "/evidence secret=x", "false", "'secret=x'"),
        ];
        for (answers, body, is_pr, says) in cases {
            let harness = Harness::new("gh", answers);
            let done = dispatch(&harness, body, is_pr);
            assert_eq!(done.status.code(), Some(1i32), "{body}");
            let calls = harness.calls();
            assert!(
                calls
                    .last()
                    .is_some_and(|call| call.starts_with("issue comment 7") && call.contains(says)),
                "{calls:?}"
            );
            assert!(
                !calls.iter().any(|call| call.starts_with("workflow run")),
                "{calls:?}"
            );
        }
    }

    fn task(harness: &Harness, env: &[(&str, &str)]) -> Output {
        let mut all = vec![
            ("DX_FLAGS", "--config=x --y"),
            ("DX_SCOPE", "//a/... -//a:b"),
            ("DX_TEST_TIMEOUT", "60"),
        ];
        all.extend_from_slice(env);
        harness.run("DX_RUN_TASK_SH", &[], &all)
    }

    #[test]
    fn build_and_test_pass_the_scope_then_the_flags() {
        for name in ["build", "test"] {
            let harness = Harness::new("bazel", "echo out; echo err >&2\n");
            dx_testing::assert_success(&task(&harness, &[("DX_TASK", name)]));
            let calls = harness.calls();
            assert_eq!(calls.len(), 1, "{calls:?}");
            assert!(calls[0].starts_with(&format!("{name} ")), "{calls:?}");
            assert!(
                calls[0].ends_with(" //a/... -//a:b --config=x --y"),
                "{calls:?}"
            );
            assert_eq!(
                calls[0].contains(" --test_timeout=60 "),
                name == "test",
                "{calls:?}"
            );
            assert_eq!(harness.read("evidence/evidence.log"), "out\nerr\n");
        }
    }

    #[test]
    fn a_failed_task_keeps_the_exit_code_and_the_log() {
        for name in ["build", "test", "coverage"] {
            let harness = Harness::new("bazel", "echo broken\nexit 3\n");
            let done = task(&harness, &[("DX_RELOCATE", "true"), ("DX_TASK", name)]);
            assert_eq!(done.status.code(), Some(3i32), "{name}");
            assert_eq!(harness.calls().len(), 1, "{name}");
            assert_eq!(harness.read("evidence/evidence.log"), "broken\n", "{name}");
        }
    }

    #[test]
    fn coverage_runs_through_dx_and_separates_the_bazel_flags() {
        let harness = Harness::new("bazel", PASS);
        dx_testing::assert_success(&task(&harness, &[("DX_TASK", "coverage")]));
        let calls = harness.calls();
        assert!(
            calls[0].ends_with(" //cli/cli:dx -- coverage //a/... -//a:b -- --config=x --y"),
            "{calls:?}"
        );
        let bare = Harness::new("bazel", PASS);
        dx_testing::assert_success(&task(&bare, &[("DX_FLAGS", ""), ("DX_TASK", "coverage")]));
        assert!(
            bare.calls()[0].ends_with(" -- coverage //a/... -//a:b"),
            "{:?}",
            bare.calls()
        );
    }

    const INSTALLED: &str =
        "case \"$*\" in\n  'info install_base') echo /root/install/abc12 ;;\nesac\n";

    #[test]
    fn a_relocated_build_runs_again_in_another_output_base_and_is_compared() {
        let harness = Harness::new("bazel", INSTALLED);
        dx_testing::assert_success(&task(
            &harness,
            &[
                ("DX_RELOCATE", "true"),
                ("DX_TASK", "build"),
                ("HOME", "/host/home"),
            ],
        ));
        let work = harness.work().display();
        let base = format!(
            "--output_user_root=/root --output_base={work}/relocated-base --noexperimental_remote_repo_contents_cache --nohome_rc --bazelrc=/host/home/.bazelrc"
        );
        let calls = harness.calls();
        assert_eq!(calls.len(), 7, "{calls:?}");
        assert!(calls[0].starts_with("build "), "{calls:?}");
        assert!(
            calls[0].contains(&format!(
                "--execution_log_compact_file={work}/evidence/first.exec.log"
            )),
            "{calls:?}"
        );
        assert_eq!(calls[1], "shutdown");
        assert!(calls[2].ends_with("//tools/testing:action_replay_tests"));
        assert_eq!(calls[3], "info install_base");
        assert!(calls[4].starts_with(&format!("{base} build ")), "{calls:?}");
        assert!(
            calls[4].contains(&format!(
                "--execution_log_compact_file={work}/evidence/relocated.exec.log"
            )),
            "{calls:?}"
        );
        assert!(
            !calls[4].contains("--notrack_incremental_state"),
            "{calls:?}"
        );
        assert_eq!(calls[5], format!("{base} shutdown"));
        assert!(
            calls[6].ends_with(&format!(
                "-- relocated {work}/evidence/first.exec.log {work}/evidence/relocated.exec.log"
            )),
            "{calls:?}"
        );
    }

    const TOOLS_AND_ENV: &str = "case \"$*\" in\n  *_file=*/first.exec.log*) seen=first ;;\n  *_file=*/relocated.exec.log*) seen=relocated ;;\n  *) exit 0 ;;\nesac\nenv > \"$RUNNER_TEMP/$seen.env\"\nfor tool in bazel env; do command -v \"$tool\"; done > \"$RUNNER_TEMP/$seen.tools\"\nwhile read -r tool; do (cd \"${tool%/*}\" && pwd -P); done < \"$RUNNER_TEMP/$seen.tools\" > \"$RUNNER_TEMP/$seen.directories\"\n[ \"$seen\" = first ] || exit \"$RELOCATED_STATUS\"\n";

    const HOST: [(&str, &str); 11] = [
        ("HOME", "/host/home"),
        ("JAVA_HOME", "/host/java"),
        ("LANG", "C.UTF-8"),
        ("LOGNAME", "runner"),
        ("TEMP", "/host/tmp"),
        ("TMP", "/host/tmp"),
        ("TMPDIR", "/host/tmp"),
        ("TZ", "UTC"),
        ("USER", "runner"),
        ("USERNAME", "runner"),
        ("USERPROFILE", "/host/home"),
    ];

    fn relocated_on(os: &str, status: i32) -> Harness {
        relocated_with(os, status, 0).0
    }

    fn relocated_with(os: &str, status: i32, removal_status: i32) -> (Harness, Output) {
        let harness = Harness::new("bazel", &format!("{INSTALLED}{TOOLS_AND_ENV}"));
        let bin = harness.work().join("bin");
        dx_testing::shell_script(
            &bin.join("cygpath"),
            "case \"$1\" in\n  -S) echo \"$RUNNER_TEMP/bin\" ;;\n  -m) printf '%s\\n' \"$3\" | sed 's#^#C:#; s#:/#;C:/#2g' ;;\n  -u) printf '%s\\n' \"$3\" | sed \"s#P:/#$RUNNER_TEMP/drive/#g; s#;#:#g\" ;;\nesac\n",
        );
        dx_testing::shell_script(
            &bin.join("subst.exe"),
            "case \"$*\" in\n  'P: C:\\') ln -s / \"$RUNNER_TEMP/drive\" ;;\n  'P: /D') rm \"$RUNNER_TEMP/drive\"; exit \"$REMOVAL_STATUS\" ;;\n  *) exit 1 ;;\nesac\n",
        );
        let relocated_status = status.to_string();
        let drive_removal_status = removal_status.to_string();
        let mut env = vec![
            ("DX_RELOCATE", "true"),
            ("DX_TASK", "build"),
            ("RELOCATED_STATUS", relocated_status.as_str()),
            ("REMOVAL_STATUS", drive_removal_status.as_str()),
            ("RUNNER_OS", os),
        ];
        env.extend_from_slice(&HOST);
        let done = task(&harness, &env);
        assert_eq!(done.status.code(), Some(status), "{os}: {done:?}");
        (harness, done)
    }

    #[test]
    fn a_relocated_build_sees_another_user_home_locale_and_temp_directory() {
        let harness = relocated_on("Linux", 0);
        let [first, relocated] = ["first.env", "relocated.env"].map(|name| harness.read(name));
        let mut changed: Vec<&str> = first
            .lines()
            .filter(|line| !relocated.lines().any(|other| other == *line))
            .filter_map(|line| line.split_once('=').map(|(name, _)| name))
            .collect();
        changed.sort_unstable();
        let mut expected: Vec<&str> = HOST.iter().map(|(name, _)| *name).collect();
        expected.extend(["PATH", "_"]);
        expected.sort_unstable();
        assert_eq!(changed, expected);
        for name in ["other-home", "other-temp"] {
            assert!(harness.work().join(name).is_dir(), "{name}");
        }
        let calls = harness.calls();
        let temp = harness.work().join("other-temp");
        assert!(
            calls[4].contains(&format!(" --sandbox_writable_path={} ", temp.display())),
            "{calls:?}"
        );
        assert!(
            calls[4].ends_with(
                " --config=x --y --repo_env=JAVA_HOME=/dx-other-java --repo_contents_cache="
            ),
            "{calls:?}"
        );
    }

    #[test]
    fn a_relocated_build_finds_the_same_host_tools_at_other_paths() {
        for os in ["Linux", "Windows"] {
            let harness = relocated_on(os, 0);
            let [first, relocated] =
                ["first.tools", "relocated.tools"].map(|name| harness.read(name));
            assert_eq!(first.lines().count(), 2, "{os}: {first}");
            assert_eq!(relocated.lines().count(), 2, "{os}: {relocated}");
            for (before, after) in first.lines().zip(relocated.lines()) {
                assert_ne!(before, after, "{os}");
            }
            assert_eq!(
                harness.read("first.directories"),
                harness.read("relocated.directories"),
                "{os}"
            );
        }
    }

    #[test]
    fn a_relocated_build_removes_the_other_paths_when_it_passes_or_fails() {
        for (os, link) in [("Linux", "other-root"), ("Windows", "drive")] {
            for status in [0, 3] {
                let harness = relocated_on(os, status);
                let link = harness.work().join(link);
                let tools = harness.read("relocated.tools");
                assert!(
                    tools.starts_with(&link.display().to_string()),
                    "{os}: {tools}"
                );
                assert!(!link.is_symlink(), "{os}, status {status}");
            }
        }
    }

    #[test]
    fn a_drive_that_cannot_be_removed_is_reported_and_keeps_the_result() {
        for status in [0, 3] {
            let (_harness, done) = relocated_with("Windows", status, 1);
            let shown = String::from_utf8_lossy(&done.stdout);
            let warnings: Vec<&str> = shown
                .lines()
                .filter(|line| line.starts_with("::warning::"))
                .collect();
            assert_eq!(
                warnings,
                ["::warning::The drive P: was not removed."],
                "{done:?}"
            );
        }
    }

    const COVERED: &str = "case \"$*\" in\n  query*) echo //a:lib ;;\n  *off*starlark*) echo False ;;\n  *starlark*) echo True ;;\n  *.query) printf '%s\\n' '//a:build (abc12)' '//a:off (def34)'; exit \"${QUERY_EXIT-0}\" ;;\n  *.path) echo path ;;\nesac\n";

    #[test]
    fn build_scripts_lists_the_instances_with_coverage_on() {
        for (exit, first) in [("0", "== //a:build (abc12)"), ("3", "INCOMPLETE")] {
            let harness = Harness::new("bazel", COVERED);
            let done = task(
                &harness,
                &[
                    ("DX_SCOPE", "//a/..."),
                    ("DX_TASK", "build_scripts"),
                    ("QUERY_EXIT", exit),
                ],
            );
            assert_eq!(
                done.status.code().map(|code| code.to_string()).as_deref(),
                Some(exit)
            );
            let covered = harness.read("evidence/build-scripts.txt");
            assert!(covered.starts_with(first), "{covered}");
            assert!(
                covered.ends_with("== //a:build (abc12)\npath\n"),
                "{covered}"
            );
            assert!(
                harness
                    .read("evidence/evidence.log")
                    .contains("1 cargo_build_script instances"),
            );
        }
    }

    #[test]
    fn build_scripts_refuses_a_scope_it_cannot_cover() {
        for (scope, answers, code) in [
            ("//a/... -//a:b", COVERED, 2i32),
            ("//a:manual", PASS, 2i32),
            ("//a:broken", "exit 7\n", 7i32),
        ] {
            let harness = Harness::new("bazel", answers);
            let done = task(
                &harness,
                &[("DX_SCOPE", scope), ("DX_TASK", "build_scripts")],
            );
            assert_eq!(done.status.code(), Some(code), "{scope}");
        }
    }

    #[test]
    fn logs_are_copied_with_their_outputs() {
        let harness = Harness::new("bazel", PASS);
        let work = harness.work();
        dx_testing::assert_success(&harness.run("DX_COLLECT_TEST_LOGS_SH", &[], &[]));
        for file in [
            "bazel-testlogs/a/one/test.log",
            "bazel-testlogs/a/one/test.xml",
            "bazel-testlogs/a/one/test.outputs/test.log",
            "bazel-testlogs/a/one/extra",
        ] {
            dx_test_scratch::write_file(work, file, file);
        }
        dx_testing::assert_success(&harness.run("DX_COLLECT_TEST_LOGS_SH", &[], &[]));
        let copied = work.join("evidence/testlogs/a/one");
        for file in ["test.log", "test.xml", "test.outputs/test.log"] {
            assert!(copied.join(file).is_file(), "{file}");
        }
        assert!(!copied.join("extra").exists());
    }

    #[test]
    fn the_remote_cache_flags_follow_the_key() {
        let harness = Harness::new("bazel", PASS);
        dx_test_scratch::write_file(harness.work(), "user.bazelrc", "common --a\n");
        let without = harness.run("DX_REMOTE_CACHE_RC_SH", &[], &[]);
        dx_testing::assert_success(&without);
        assert!(String::from_utf8_lossy(&without.stdout).starts_with("::warning::"));
        assert_eq!(harness.read("user.bazelrc"), "common --a\n");
        dx_testing::assert_success(&harness.run(
            "DX_REMOTE_CACHE_RC_SH",
            &[],
            &[("BAZEL_CONFIG", "--config=ci"), ("BB_ARGS", "--b --c")],
        ));
        assert_eq!(
            harness.read("user.bazelrc"),
            "common --a\ncommon --config=ci\ncommon --b --c\n"
        );
    }
}
