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
        let harness = Harness::new("gh", PASS);
        let done = harness.run(
            "DX_POST_STATUS_SH",
            &["final"],
            &[
                (
                    "DX_PLATFORMS",
                    "linux_x86_64 macos_arm64 windows_x86_64 linux_arm64",
                ),
                (
                    "DX_RESULTS",
                    "linux_x86_64=success macos_arm64=failure windows_x86_64=cancelled",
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
        assert_eq!(harness.calls(), expected);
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

    fn dispatch(harness: &Harness, body: &str) -> Output {
        harness.run(
            "DX_DISPATCH_SH",
            &[],
            &[("DX_BODY", body), ("DX_NUMBER", "7"), ("DX_REF", "feature")],
        )
    }

    const DISPATCHING: &str = "case \"$1 $2 $*\" in\n  'run list '*first*) echo https://github.example/run/1 ;;\n  'run list '*) echo '[1,2]' ;;\nesac\n";

    fn dispatched(harness: &Harness) -> String {
        harness
            .calls()
            .into_iter()
            .find(|call| call.starts_with("workflow run"))
            .expect("a dispatch")
    }

    #[test]
    fn a_review_dispatches_its_first_line_on_the_pull_request_branch() {
        let harness = Harness::new("gh", DISPATCHING);
        dx_test_scratch::write_file(harness.work(), "globbed", "");
        let done = dispatch(
            &harness,
            "/evidence platforms=[\"linux_x86_64\"] scope=//a/... * flags=--x --y\r\ntask=build",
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
    fn a_command_that_cannot_run_gets_a_reply_that_says_why() {
        let cases = [
            (DISPATCHING, "/evidence task=test nope", "'nope'", false),
            (DISPATCHING, "/evidence secret=x", "'secret=x'", false),
            (
                "[ \"$1\" != workflow ]\n",
                "/evidence task=test",
                "could not dispatch",
                true,
            ),
        ];
        for (answers, body, says, tries) in cases {
            let harness = Harness::new("gh", answers);
            let done = dispatch(&harness, body);
            assert_eq!(done.status.code(), Some(1i32), "{body}");
            let calls = harness.calls();
            assert!(
                calls
                    .last()
                    .is_some_and(|call| call.starts_with("issue comment 7") && call.contains(says)),
                "{calls:?}"
            );
            assert_eq!(
                calls.iter().any(|call| call.starts_with("workflow run")),
                tries,
                "{calls:?}"
            );
        }
    }

    fn validate(harness: &Harness, inputs: &[(&str, &str)]) -> Output {
        dx_test_scratch::write_file(
            harness.work(),
            "tools/ci/input_validation/hosts.txt",
            "linux_x86_64 ubuntu-latest\nwindows_arm64 windows-11-arm\n",
        );
        let output = harness.work().join("output").display().to_string();
        let mut env = vec![
            ("DX_PLATFORMS", r#"["linux_x86_64"]"#),
            ("DX_SCOPE", "//a:t"),
            ("DX_TASK", "test"),
            ("GITHUB_OUTPUT", output.as_str()),
        ];
        env.extend_from_slice(inputs);
        harness.run("DX_VALIDATE_INPUTS_SH", &[], &env)
    }

    #[test]
    fn accepted_inputs_become_normalized_step_outputs() {
        type Case<'a> = (&'a [(&'a str, &'a str)], [&'a str; 4]);
        let cases: [Case<'_>; 16] = [
            (&[], ["//a:t", "test", "", "false"]),
            (
                &[("DX_SCOPE", "//a/...\t//b:t\n//c:*  //d/private/...")],
                ["//a/... //b:t //c:* //d/private/...", "test", "", "false"],
            ),
            (
                &[("DX_FLAGS", "--//cc:compiler=msvc  --config=ci")],
                ["//a:t", "test", "--//cc:compiler=msvc --config=ci", "false"],
            ),
            (
                &[
                    ("DX_PLATFORMS", r#"[ "linux_x86_64", "windows_arm64" ]"#),
                    ("DX_RELOCATE", "true"),
                    ("DX_TASK", "build"),
                    ("DX_WINDOWS_SYMLINKS", "off"),
                ],
                ["//a:t", "build", "", "true"],
            ),
            (
                &[("DX_RELOCATE", "true"), ("DX_WINDOWS_SYMLINKS", "on")],
                ["//a:t", "test", "", "true"],
            ),
            (
                &[("DX_RELOCATE", "false"), ("DX_TASK", "coverage")],
                ["//a:t", "coverage", "", "false"],
            ),
            (
                &[("DX_TASK", "build_scripts")],
                ["//a:t", "build_scripts", "", "false"],
            ),
            (&[("DX_TASK", "check")], ["//a:t", "check", "", "false"]),
            (
                &[
                    ("DX_SCOPE", "--coverage --no-coverage-min //..."),
                    ("DX_TASK", "check"),
                ],
                ["--coverage --no-coverage-min //...", "check", "", "false"],
            ),
            (
                &[("DX_SCOPE", "//a/b/... //c/..."), ("DX_TASK", "check_list")],
                ["//a/b/... //c/...", "check_list", "", "false"],
            ),
            (
                &[("DX_SCOPE", "//..."), ("DX_TASK", "check_list")],
                ["//...", "check_list", "", "false"],
            ),
            (
                &[("DX_SCOPE", "//..."), ("DX_TASK", "check_scale_10000")],
                ["//...", "check_scale_10000", "", "false"],
            ),
            (
                &[("DX_SCOPE", "//..."), ("DX_TASK", "check_scale_50000")],
                ["//...", "check_scale_50000", "", "false"],
            ),
            (
                &[("DX_SCOPE", "//..."), ("DX_TASK", "check_scale_go")],
                ["//...", "check_scale_go", "", "false"],
            ),
            (
                &[("DX_SCOPE", "//..."), ("DX_TASK", "check_scale_mixed")],
                ["//...", "check_scale_mixed", "", "false"],
            ),
            (
                &[
                    ("DX_SCOPE", "//..."),
                    ("DX_TASK", "check_scale_mixed_files"),
                ],
                ["//...", "check_scale_mixed_files", "", "false"],
            ),
        ];
        for (inputs, [scope, name, flags, relocate]) in cases {
            let harness = Harness::new("bazel", PASS);
            dx_testing::assert_success(&validate(&harness, inputs));
            let simulator = matches!(name, "test" | "coverage");
            assert_eq!(
                harness.read("output"),
                format!(
                    "scope={scope}\ntask={name}\ntest_timeout=\nflags={flags}\nrelocate={relocate}\nsimulator={simulator}\nsimulator_runtime=\n"
                )
            );
            assert!(harness.calls().is_empty(), "{inputs:?}");
        }
    }

    #[test]
    fn a_simulator_runtime_in_the_flags_is_the_one_that_boots() {
        let flags = "--config=ci --//apple:simulator_runtime=17.5 --//cc:compiler=msvc";
        for task in ["test", "build"] {
            let harness = Harness::new("bazel", PASS);
            let inputs = [("DX_FLAGS", flags), ("DX_TASK", task)];
            dx_testing::assert_success(&validate(&harness, &inputs));
            let outputs = harness.read("output");
            assert!(
                outputs.ends_with("\nsimulator=true\nsimulator_runtime=17.5\n"),
                "{task}: {outputs}"
            );
        }
    }

    #[test]
    fn a_rejected_input_is_named_and_writes_no_step_output() {
        let cases: [(&str, &[(&str, &str)]); 7] = [
            (
                "DX_SCOPE",
                &[
                    ("", "at least one target pattern"),
                    (" \t\n", "at least one target pattern"),
                    ("//a/... b/...", "'b/...'"),
                    ("//a/... //$(id)", "'//$(id)'"),
                    ("//a`id`", "'//a`id`'"),
                    ("//a;id", "'//a;id'"),
                    ("//a|b", "'//a|b'"),
                    ("//\"a\"", "'//\"a\"'"),
                    ("@other//a", "'@other//a'"),
                    ("-//a", "'-//a'"),
                    ("//a:", "'//a:'"),
                    ("//a:b:c", "'//a:b:c'"),
                    ("//a:*b", "'//a:*b'"),
                    ("*", "'*'"),
                    ("--coverage //...", "'--coverage'"),
                ],
            ),
            (
                "DX_PLATFORMS",
                &[
                    ("", "JSON array"),
                    ("[]", "JSON array"),
                    ("[1]", "JSON array"),
                    ("[linux", "JSON array"),
                    ("{}", "JSON array"),
                    (r#""linux_x86_64""#, "JSON array"),
                    (r#"[["linux_x86_64"]]"#, "JSON array"),
                    (r#"["linux_x86_64 windows_arm64"]"#, "JSON array"),
                    (r#"["linux_x86_64","linux_x86_64"]"#, "twice"),
                    (r#"["plan9_x86_64"]"#, "unknown platform 'plan9_x86_64'"),
                ],
            ),
            (
                "DX_TEST_TIMEOUT",
                &[
                    ("1.5", "whole seconds"),
                    ("10s", "whole seconds"),
                    ("$(id)", "whole seconds"),
                    ("10\ntask=x", "whole seconds"),
                ],
            ),
            (
                "DX_FLAGS",
                &[
                    ("--output_base=x", "'--output_base=x'"),
                    ("--config=ci --//a:b", "'--//a:b'"),
                    ("--//a:b=", "'--//a:b='"),
                    ("--//=b", "'--//=b'"),
                    ("--//a:b=$(id)", "'--//a:b=$(id)'"),
                    ("--config=", "'--config='"),
                    ("-c", "'-c'"),
                ],
            ),
            (
                "DX_TASK",
                &[
                    ("deploy", "'deploy'"),
                    ("check_scale_", "'check_scale_'"),
                    ("check_scale_200", "'check_scale_200'"),
                    ("test\nflags=x", "task must be"),
                ],
            ),
            ("DX_RELOCATE", &[("yes", "'yes'")]),
            ("DX_WINDOWS_SYMLINKS", &[("OFF", "'OFF'")]),
        ];
        for (name, values) in cases {
            for &(value, says) in values {
                assert_rejected(&[(name, value)], says);
            }
        }
        for name in [
            "coverage",
            "build_scripts",
            "check",
            "check_list",
            "check_scale_10000",
        ] {
            assert_rejected(
                &[
                    ("DX_RELOCATE", "true"),
                    ("DX_SCOPE", "//..."),
                    ("DX_TASK", name),
                ],
                "relocate supports test and build",
            );
        }
    }

    #[test]
    fn a_check_list_takes_only_whole_directories_and_no_flags() {
        for (scope, says) in [
            ("//a", "'//a'"),
            ("//a:t", "'//a:t'"),
            ("//a/... //b:all", "'//b:all'"),
            ("//a/... //c:*", "'//c:*'"),
            ("//a...", "'//a...'"),
            ("//a:b/...", "'//a:b/...'"),
            ("//a/... //...", "'//...'"),
        ] {
            assert_rejected(&[("DX_SCOPE", scope), ("DX_TASK", "check_list")], says);
        }
        assert_rejected(
            &[
                ("DX_FLAGS", "--config=ci"),
                ("DX_SCOPE", "//a/..."),
                ("DX_TASK", "check_list"),
            ],
            "takes no flags",
        );
    }

    #[test]
    fn a_check_scale_run_takes_the_whole_scope_no_flags_and_only_linux_x86_64() {
        for (name, value, says) in [
            ("DX_SCOPE", "//a/...", "'//a/...'"),
            ("DX_SCOPE", "//... //a/...", "'//... //a/...'"),
            ("DX_FLAGS", "--config=ci", "takes no flags"),
            ("DX_PLATFORMS", r#"["windows_arm64"]"#, "'windows_arm64'"),
            (
                "DX_PLATFORMS",
                r#"["linux_x86_64","windows_arm64"]"#,
                "'linux_x86_64 windows_arm64'",
            ),
        ] {
            for task in ["check_scale_10000", "check_scale_mixed"] {
                assert_rejected(
                    &[("DX_SCOPE", "//..."), ("DX_TASK", task), (name, value)],
                    says,
                );
            }
        }
    }

    fn assert_rejected(inputs: &[(&str, &str)], says: &str) {
        let harness = Harness::new("bazel", PASS);
        let done = validate(&harness, inputs);
        assert_eq!(done.status.code(), Some(1i32), "{inputs:?}");
        let error = String::from_utf8_lossy(&done.stderr);
        assert!(
            error.starts_with("evidence input rejected: ") && error.contains(says),
            "{inputs:?}: {error}"
        );
        assert!(!harness.work().join("output").exists(), "{inputs:?}");
    }

    fn task(harness: &Harness, env: &[(&str, &str)]) -> Output {
        let mut all = vec![
            ("DX_FLAGS", "--config=x --y"),
            ("DX_SCOPE", "//a/... -//a:b"),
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
            assert!(!calls[0].contains(" --test_timeout"), "{calls:?}");
            assert_eq!(harness.read("evidence/evidence.log"), "out\nerr\n");
        }
    }

    #[test]
    fn a_given_test_timeout_reaches_the_test_run_only() {
        for name in ["build", "test"] {
            let harness = Harness::new("bazel", PASS);
            let inputs = [("DX_TASK", name), ("DX_TEST_TIMEOUT", "60")];
            dx_testing::assert_success(&validate(&harness, &inputs));
            assert!(harness.read("output").contains("\ntest_timeout=60\n"));
            dx_testing::assert_success(&task(&harness, &inputs));
            let calls = harness.calls();
            assert_eq!(
                calls[0].contains(" --test_timeout=60 "),
                name == "test",
                "{calls:?}"
            );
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

    const RECORDS: &str = "while [ \"$1\" != --record ]; do shift; done\necho scope > \"$2\"\necho recorded\nexit \"${RECORD_EXIT-0}\"\n";

    #[test]
    fn a_check_list_is_recorded_for_the_directories_of_the_scope() {
        for (scope, directories) in [("//a/b/... //c/...", " a/b c"), ("//...", "")] {
            let harness = Harness::new("bazel", RECORDS);
            dx_testing::assert_success(&task(
                &harness,
                &[
                    ("DX_FLAGS", ""),
                    ("DX_SCOPE", scope),
                    ("DX_TASK", "check_list"),
                ],
            ));
            let calls = harness.calls();
            assert_eq!(calls.len(), 1, "{calls:?}");
            assert!(
                calls[0].ends_with(&format!("/check-list.txt{directories}")),
                "{calls:?}"
            );
            assert_eq!(harness.read("evidence/check-list.txt"), "scope\n");
            assert_eq!(harness.read("evidence/evidence.log"), "recorded\n");
        }
    }

    #[test]
    fn a_check_scale_report_is_recorded_for_the_setup_in_the_task_name() {
        for (name, setup) in [
            ("check_scale_10000", "10000 go 8192 -- --nobuild"),
            ("check_scale_50000", "50000 go 8192 -- --nobuild"),
            ("check_scale_go", "200 go 8192"),
            ("check_scale_mixed", "200 mixed 8192"),
            ("check_scale_mixed_files", "200 mixed_files 8192"),
        ] {
            let harness = Harness::new("bazel", RECORDS);
            dx_testing::assert_success(&task(
                &harness,
                &[("DX_FLAGS", ""), ("DX_SCOPE", "//..."), ("DX_TASK", name)],
            ));
            let calls = harness.calls();
            assert_eq!(calls.len(), 1, "{calls:?}");
            assert!(
                calls[0].ends_with(&format!("/check-scale.json {setup}")),
                "{calls:?}"
            );
            assert!(!calls[0].contains("/evidence/"), "{calls:?}");
            assert_eq!(harness.read("evidence/check-scale.json"), "scope\n");
            assert_eq!(harness.read("evidence/evidence.log"), "recorded\n");
        }
    }

    #[test]
    fn a_failed_recording_fails_the_task_and_leaves_only_the_log() {
        for name in ["check_list", "check_scale_10000"] {
            for (answers, exit) in [(RECORDS, 3i32), (PASS, 1i32)] {
                let harness = Harness::new("bazel", answers);
                let done = task(
                    &harness,
                    &[
                        ("DX_SCOPE", "//..."),
                        ("DX_TASK", name),
                        ("RECORD_EXIT", "3"),
                    ],
                );
                assert_eq!(done.status.code(), Some(exit), "{name}: {answers:?}");
                let left: Vec<_> = std::fs::read_dir(harness.work().join("evidence"))
                    .expect("list the evidence")
                    .map(|entry| entry.expect("an entry").file_name())
                    .collect();
                assert_eq!(left, ["evidence.log"], "{name}: {answers:?}");
            }
        }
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

    const ANALYZED: &str = "case \"$*\" in\n  query*) echo //a:lib ;;\n  cquery*) cat graph.json; exit \"${QUERY_EXIT-0}\" ;;\nesac\n";

    fn node(label: &str, class: &str, config: &str, deps: &[(&str, &str)]) -> String {
        let deps = deps
            .iter()
            .map(|(dep, dep_config)| {
                format!(r#"{{"label":"{dep}","configurationChecksum":"{dep_config}9"}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"target":{{"type":"RULE","rule":{{"name":"{label}","ruleClass":"{class}","configuredRuleInput":[{deps}]}}}},"configuration":{{"checksum":"{config}9"}}}}"#
        )
    }

    fn generated(label: &str, rule: &str, config: &str) -> String {
        format!(
            r#"{{"target":{{"type":"GENERATED_FILE","generatedFile":{{"name":"{label}","generatingRule":"{rule}"}}}},"configuration":{{"checksum":"{config}9"}}}}"#
        )
    }

    fn graph(nodes: &[String]) -> String {
        let configurations = [("aaaaaaa", "true"), ("bbbbbbb", "false")].map(|(id, covered)| {
            format!(
                r#"{{"checksum":"{id}9","fragmentOptions":[{{"name":"CoreOptions","options":[{{"name":"stamp","value":"true"}},{{"name":"collect_code_coverage","value":"{covered}"}}]}}]}}"#
            )
        });
        format!(
            r#"{{"results":[{}],"configurations":[{}]}}"#,
            nodes.join(","),
            configurations.join(",")
        )
    }

    fn build_scripts(nodes: &[String], exit: &str) -> (Harness, Option<i32>) {
        let harness = Harness::new("bazel", ANALYZED);
        dx_test_scratch::write_file(harness.work(), "graph.json", &graph(nodes));
        let done = task(
            &harness,
            &[
                ("DX_SCOPE", "//a/..."),
                ("DX_TASK", "build_scripts"),
                ("QUERY_EXIT", exit),
            ],
        );
        (harness, done.status.code())
    }

    #[test]
    fn build_scripts_prints_one_shortest_path_to_each_instance_with_coverage_on() {
        const ON: &str = "aaaaaaa";
        const OFF: &str = "bbbbbbb";
        let top = |deps| node("//a:lib", "rust_library", ON, deps);
        let script = node("//a:build", "cargo_build_script", ON, &[]);
        let cases = [
            ("no build script", vec![], ""),
            (
                "coverage off",
                vec![
                    top(&[("//a:build", OFF)]),
                    node("//a:build", "cargo_build_script", OFF, &[]),
                ],
                "",
            ),
            (
                "both configurations",
                vec![
                    top(&[("//a:build", OFF), ("//a:build", ON)]),
                    node("//a:build", "cargo_build_script", OFF, &[]),
                    script.clone(),
                ],
                "== //a:build (aaaaaaa)\n//a:lib (aaaaaaa)\n//a:build (aaaaaaa)\n",
            ),
            (
                "two ways",
                vec![
                    node("//a:mid", "rust_library", OFF, &[("//a:build", ON)]),
                    top(&[("//a:far", ON), ("//a:mid", OFF), ("//b:unlisted", ON)]),
                    node("//a:far", "rust_library", ON, &[("//a:farther", ON)]),
                    node("//a:farther", "rust_library", ON, &[("//a:build", ON)]),
                    script.clone(),
                ],
                "== //a:build (aaaaaaa)\n//a:lib (aaaaaaa)\n//a:mid (bbbbbbb)\n//a:build (aaaaaaa)\n",
            ),
            (
                "generated file",
                vec![
                    top(&[("//a:out.rs", ON)]),
                    generated("//a:out.rs", "//a:build", ON),
                    script,
                ],
                "== //a:build (aaaaaaa)\n//a:lib (aaaaaaa)\n//a:out.rs (aaaaaaa)\n//a:build (aaaaaaa)\n",
            ),
        ];
        for (name, nodes, expected) in cases {
            let (harness, code) = build_scripts(&nodes, "0");
            assert_eq!(code, Some(0i32), "{name}");
            assert_eq!(
                harness.read("evidence/build-scripts.txt"),
                expected,
                "{name}"
            );
            let calls = harness.calls();
            assert_eq!(calls.len(), 2, "{name}: {calls:?}");
            assert!(calls[0].starts_with("query "), "{name}: {calls:?}");
            assert!(calls[1].starts_with("cquery "), "{name}: {calls:?}");
        }
    }

    #[test]
    fn build_scripts_marks_the_list_of_a_partly_analyzed_scope() {
        let nodes = [node("//a:build", "cargo_build_script", "aaaaaaa", &[])];
        let (harness, code) = build_scripts(&nodes, "3");
        assert_eq!(code, Some(3i32));
        let covered = harness.read("evidence/build-scripts.txt");
        assert!(covered.starts_with("INCOMPLETE"), "{covered}");
        assert!(
            covered.ends_with("== //a:build (aaaaaaa)\n//a:build (aaaaaaa)\n"),
            "{covered}"
        );
    }

    #[test]
    fn build_scripts_refuses_a_scope_it_cannot_cover() {
        for (scope, answers, code) in [
            ("//a/... -//a:b", ANALYZED, 2i32),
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
