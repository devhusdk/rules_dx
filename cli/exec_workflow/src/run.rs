#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Harness;
    use dx_cli_testing::{
        Launch, ProbeRun, event, event_codes, event_kinds, events_of_kind, expect_args_contain,
        finished_event, graph_rule, invocation, json_events, plan_summaries, stderr_diagnostics,
    };
    use dx_plan::args::parse;
    use dx_plan::plan::BAZEL_SETTINGS;
    use dx_plan::resolve::ResolveError;

    #[test]
    fn run_json_correlates_label_with_at_sign() {
        let harness = Harness::new("run-at-label");
        let inv = invocation(&["run", "@repo//app:bin", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(0i32), Some(7i32)]);
        let (code, out) = (run.code, run.out);
        assert_eq!(code, 7i32, "{out}");
        let events = json_events(&out);
        let error = event(&events, "error");
        let correlation = error["correlation"].as_str().expect("correlation");
        dx_output::check_correlation(correlation).expect("valid correlation");
        assert!(correlation.starts_with("run:_repo//app:bin-"), "{out}");
    }

    #[test]
    fn run_label_passthrough_preserves_status_on_stderr() {
        let harness = Harness::new("run-ok");
        let (code, out, err) = harness.run(&["run", "//app:bin", "--", "--port=8080"]);
        assert_eq!(code, 0i32);
        assert_eq!(out, "");
        assert!(err.contains("Running run for //app:bin"), "{err}");
        let harness_9 = Harness {
            bazel_code: 7,
            ..Harness::new("run-fails")
        };
        let (code_9, _, _) = harness_9.run(&["run", "//app:bin"]);
        assert_eq!(code_9, 7i32);
    }

    #[test]
    fn run_keeps_app_args_out_of_dx_parsing() {
        let harness = Harness::new("run-apply-args");
        let inv = invocation(&["run", "//app:bin", "--", "--apply"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//app:bin"], &[]),
                Launch::new("run", &["//app:bin"], &["--apply"]),
            ]
        );
        assert!(!run.argv[0].contains(&"--apply".to_owned()), "{run:?}");
    }

    fn option_slice<'a>(argv: &'a [String], verb: &str) -> &'a [String] {
        let start = argv.iter().position(|word| word == verb).expect("verb") + 1;
        let end = argv
            .iter()
            .position(|word| word == "//app:bin")
            .expect("label");
        &argv[start..end]
    }

    #[test]
    fn run_bazel_options_reach_build_and_run_but_not_the_app() {
        let harness = Harness::new("run-bazel-options");
        let inv = invocation(&[
            "run",
            "--bazel-option=--jobs=4",
            "--bazel-option",
            "--config=ci",
            "//app:bin",
            "--",
            "--port=8080",
        ]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//app:bin"], &[]),
                Launch::new("run", &["//app:bin"], &["--port=8080"]),
            ]
        );
        let build_options = option_slice(&run.argv[0], "build");
        let run_options = option_slice(&run.argv[1], "run");
        assert_eq!(build_options, run_options, "{run:?}");
        let jobs = build_options.iter().position(|word| word == "--jobs=4");
        let config = build_options.iter().position(|word| word == "--config=ci");
        assert!(jobs.is_some() && jobs < config, "{build_options:?}");
        assert!(!run.argv[0].contains(&"--port=8080".to_owned()), "{run:?}");
    }

    #[test]
    fn run_rejects_a_startup_bazel_option_before_launching() {
        let harness = Harness::new("run-bazel-option-startup");
        let inv = invocation(&["run", "--bazel-option=--output_base=/x", "//app:bin"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 2i32, "{run:?}");
        assert!(run.argv.is_empty(), "{run:?}");
    }

    #[test]
    fn run_builds_then_starts_the_app() {
        let harness = Harness::new("run-build-then-app");
        let run = harness.probe_with(
            &invocation(&["run", "//app:bin", "--output=json", "--", "--port=8080"]),
            &[Some(0i32)],
        );
        assert_eq!(run.code, 0i32, "{run:?}");
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//app:bin"], &[]),
                Launch::new("run", &["//app:bin"], &["--port=8080"]),
            ]
        );
        let (build, app) = (&run.argv[0], &run.argv[1]);
        assert!(!build.contains(&"--port=8080".to_owned()), "{build:?}");
        for setting in BAZEL_SETTINGS {
            assert!(build.contains(&setting.to_owned()), "{build:?}");
            assert!(app.contains(&setting.to_owned()), "{app:?}");
        }
        let events = json_events(&run.out);
        let kinds = event_kinds(&events);
        assert_eq!(kinds[0], "command_started", "{kinds:?}");
        assert_eq!(kinds[kinds.len() - 1], "command_finished", "{kinds:?}");
    }

    #[test]
    fn run_build_failure_reports_bazel_failed() {
        for targets in [&["//app:bin"][..], &["//a:bin", "//b:bin"][..]] {
            let mut words = vec!["run"];
            words.extend(targets);
            words.push("--output=json");
            let harness = Harness::new("run-build-fail");
            let run = harness.probe_with(&invocation(&words), &[Some(1i32)]);
            assert_eq!(run.code, 1i32, "{words:?}: {run:?}");
            assert_eq!(run.launches(), [Launch::new("build", targets, &[])]);
            let events = json_events(&run.out);
            assert_eq!(event_codes(&events), ["bazel_failed"], "{}", run.out);
            assert_eq!(finished_event(&events)["exit_code"], 1i32, "{}", run.out);
        }
    }

    fn probe_skips(harness: &Harness, words: &[&str], codes: &[Option<i32>]) -> (ProbeRun, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut run = harness.probe_streams(&invocation(words), codes, &mut out, &mut err);
        run.out = String::from_utf8(out).expect("stdout");
        (run, String::from_utf8(err).expect("stderr"))
    }

    #[test]
    fn run_skips_each_incompatible_target_with_one_line() {
        let harness = Harness::new("run-skip-some");
        harness.query.script_stdout(
            "@@//b:bin incompatible\n@@//a:bin bazel-out/k8-fastbuild/bin/a/bin\n@@//c:bin incompatible\n",
        );
        let (run, err) = probe_skips(
            &harness,
            &["run", "//a:bin", "//b:bin", "//c:bin"],
            &[Some(0i32), Some(0i32)],
        );
        assert_eq!(run.code, 0i32, "{err}");
        let probe = harness.query.calls.borrow();
        assert_eq!(probe.len(), 1, "{probe:?}");
        expect_args_contain(&probe[0], &["cquery", "--keep_going"]);
        assert!(
            probe[0].contains(&"//a:bin + //b:bin + //c:bin".to_owned()),
            "{probe:?}"
        );
        let skips: Vec<&str> = err
            .lines()
            .filter(|line| line.contains("skipped"))
            .collect();
        assert_eq!(
            skips,
            [
                "dx: skipped //b:bin: incompatible with this platform",
                "dx: skipped //c:bin: incompatible with this platform",
            ],
            "{err}"
        );
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//a:bin"], &[]),
                Launch::new("run", &["//a:bin"], &[]),
            ]
        );
    }

    #[test]
    fn run_skips_the_windows_lints_of_a_target_windows_cannot_build() {
        let harness = Harness::new("run-skip-not-windows");
        harness.query.script_stdout(concat!(
            "@@//rust/tests:lint_not_windows_linux_x86_64 bazel-out/k8-fastbuild/bin/rust/tests/lint_not_windows_linux_x86_64\n",
            "@@//rust/tests:lint_not_windows_macos_arm64 bazel-out/k8-fastbuild/bin/rust/tests/lint_not_windows_macos_arm64\n",
            "@@//rust/tests:lint_not_windows_windows_arm64 incompatible\n",
            "@@//rust/tests:lint_not_windows_windows_x86_64 incompatible\n",
        ));
        let (run, err) = probe_skips(
            &harness,
            &[
                "run",
                "//rust/tests:lint_not_windows_linux_x86_64",
                "//rust/tests:lint_not_windows_macos_arm64",
                "//rust/tests:lint_not_windows_windows_arm64",
                "//rust/tests:lint_not_windows_windows_x86_64",
            ],
            &[Some(0i32), Some(0i32), Some(0i32)],
        );
        assert_eq!(run.code, 0i32, "{err}");
        let skips: Vec<&str> = err
            .lines()
            .filter(|line| line.contains("skipped"))
            .collect();
        assert_eq!(
            skips,
            [
                "dx: skipped //rust/tests:lint_not_windows_windows_arm64: incompatible with this platform",
                "dx: skipped //rust/tests:lint_not_windows_windows_x86_64: incompatible with this platform",
            ],
            "{err}"
        );
        let linux = "//rust/tests:lint_not_windows_linux_x86_64";
        let macos = "//rust/tests:lint_not_windows_macos_arm64";
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &[linux, macos], &[]),
                Launch::new("run", &[linux], &[]),
                Launch::new("run", &[macos], &[]),
            ]
        );
    }

    #[test]
    fn run_json_reports_each_skipped_target_as_a_notice() {
        let harness = Harness::new("run-skip-json");
        harness
            .query
            .script_stdout("//b:bin incompatible\n//a:bin bazel-out/k8-fastbuild/bin/a/bin\n");
        let (run, _) = probe_skips(
            &harness,
            &["run", "//a:bin", "//b:bin", "--output=json"],
            &[Some(0i32), Some(0i32)],
        );
        assert_eq!(run.code, 0i32, "{}", run.out);
        let events = json_events(&run.out);
        let notices: Vec<_> = events_of_kind(&events, "notice")
            .into_iter()
            .filter(|notice| notice["code"] == "targets_skipped")
            .collect();
        assert_eq!(notices.len(), 1, "{}", run.out);
        assert_eq!(
            notices[0]["message"],
            serde_json::json!("skipped //b:bin: incompatible with this platform"),
            "{}",
            run.out
        );
    }

    #[test]
    fn run_fails_when_every_target_is_incompatible() {
        let harness = Harness::new("run-skip-all");
        harness
            .query
            .script_stdout("@@//a:bin incompatible\n@@//b:bin incompatible\n");
        let (run, err) = probe_skips(&harness, &["run", "//a:bin", "//b:bin"], &[Some(0i32)]);
        assert_eq!(run.code, dx_process::pre_exec_code(), "{err}");
        assert!(run.argv.is_empty(), "{run:?}");
        assert!(
            err.contains("every run target is incompatible with this platform: //a:bin //b:bin"),
            "{err}"
        );
    }

    #[test]
    fn run_one_target_leaves_incompatibility_to_bazel() {
        let harness = Harness::new("run-skip-one");
        let (run, err) = probe_skips(&harness, &["run", "//a:bin"], &[Some(0i32), Some(0i32)]);
        assert_eq!(run.code, 0i32, "{err}");
        assert!(harness.query.calls.borrow().is_empty(), "{err}");
        assert!(!err.contains("skipped"), "{err}");
    }

    #[test]
    fn run_rejects_apply() {
        let err = parse(&[
            "run".to_owned(),
            "--apply".to_owned(),
            "//app:bin".to_owned(),
        ])
        .expect_err("run takes no --apply");
        assert!(err.to_string().contains("--apply"), "{err}");
    }

    #[test]
    fn run_empty_scope_lists_runnables() {
        let harness = Harness::new("run-empty");
        harness.query.script_stdout("//app:two\n//app:one\n");
        harness
            .query
            .script_stdout("@@//app:two|True\n@@//app:one|True\n");
        let (code, _, err) = harness.run(&["run"]);
        assert_eq!(code, 2i32);
        assert!(err.contains("pass one of: //app:one, //app:two"), "{err}");
    }

    #[test]
    fn run_empty_scope_says_when_only_a_test_runs() {
        for (tests, notice) in [
            (
                "//app:only\n",
                Some("this workspace has no program to run, only the test //app:only: running it"),
            ),
            ("", None),
        ] {
            for json in [false, true] {
                let harness = Harness::new("run-only-test");
                harness.query.script_stdout("//app:only\n");
                harness.query.script_stdout("@@//app:only|True\n");
                harness.query.script_stdout(tests);
                let words: &[&str] = if json {
                    &["run", "--output=json"]
                } else {
                    &["run"]
                };
                let (run, err) = probe_skips(&harness, words, &[Some(0i32), Some(0i32)]);
                assert_eq!(run.code, 0i32, "{err}");
                let messages: Vec<String> = if json {
                    events_of_kind(&json_events(&run.out), "notice")
                        .iter()
                        .filter(|event| event["code"] == "only_test_runs")
                        .filter_map(|event| event["message"].as_str().map(str::to_owned))
                        .collect()
                } else {
                    err.lines()
                        .filter_map(|line| line.strip_prefix("dx: "))
                        .filter(|line| line.contains("only the test"))
                        .map(str::to_owned)
                        .collect()
                };
                assert_eq!(
                    messages.first().map(String::as_str),
                    notice,
                    "{err}{}",
                    run.out
                );
            }
        }
    }

    #[test]
    fn run_file_without_runnable_is_a_scope_error() {
        let harness = Harness::new("run-norunnable");
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/a.py", "x = 1\n");
        harness
            .query
            .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
        harness.query.script_stdout("@@//pkg:lib|False\n");
        let (code, _, err) = harness.run(&["run", "pkg/a.py"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("no_runnable"), "{err}");
    }

    #[test]
    fn resolve_failures_map_every_run_variant_to_a_code() {
        for (error, code) in [
            (
                ResolveError::NoRunnable {
                    scopes: vec!["a".to_owned()],
                },
                "no_runnable",
            ),
            (
                ResolveError::AmbiguousRunnable {
                    candidates: vec!["//a:one".to_owned(), "//a:two".to_owned()],
                },
                "ambiguous_runnable",
            ),
            (
                ResolveError::NoTests {
                    owners: vec!["//a:lib".to_owned()],
                },
                "no_tests",
            ),
            (ResolveError::EmptyScope, "invalid_scope"),
        ] {
            assert_eq!(Failure::resolve(&error).code.name(), code);
        }
    }

    #[test]
    fn run_ambiguous_is_a_scope_error() {
        let harness = Harness::new("run-amb");
        harness.write_source("app/BUILD.bazel", "");
        harness.query.script_stdout("//app:two\n//app:one\n");
        harness
            .query
            .script_stdout("@@//app:two|True\n@@//app:one|True\n");
        let (code, _, err) = harness.run(&["run", "app"]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("ambiguous_runnable"), "{err}");
    }

    #[test]
    fn run_bad_report_is_pre_exec() {
        let args: Vec<String> = ["run", "//app:bin", "--report=sarif=a.sarif"]
            .iter()
            .map(ToString::to_string)
            .collect();
        let err = parse(&args).expect_err("run report must fail parse");
        assert!(err.to_string().contains("--report"), "{err:?}");
    }

    #[test]
    fn run_live_json_streams_operations_and_finished() {
        let harness = Harness::new("run-live-json");
        let (code, out, err) = harness.run(&["run", "//app:bin", "--output=json"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let events = json_events(&out);
        let kinds = event_kinds(&events);
        assert_eq!(kinds[0], "command_started");
        assert!(kinds.contains(&"operation"), "{kinds:?}");
        assert_eq!(kinds[kinds.len() - 1], "command_finished");
        let op = event(&events, "operation");
        assert_eq!(op["phase"], serde_json::json!("execute"));
        assert_eq!(op["scope"], serde_json::json!(["//app:bin"]));
        assert_eq!(op["correlation"], serde_json::json!("run://app:bin"));
        assert_eq!(
            events.last().expect("finished")["exit_code"],
            serde_json::json!(0i32)
        );
        assert_eq!(err, "", "{err}");
    }

    #[test]
    fn run_live_json_failure_emits_explainer() {
        let harness = Harness::new("run-live-json-fail");
        let inv = invocation(&["run", "//app:bin", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(0i32), Some(7i32)]);
        let (code, out) = (run.code, run.out);
        assert_eq!(code, 7i32, "{out}");
        let events = json_events(&out);
        assert_eq!(event_codes(&events), ["application_failed"], "{out}");
        let error = event(&events, "error");
        assert_eq!(error["cause"], serde_json::json!("application"), "{out}");
        assert_eq!(error["exit_code"], serde_json::json!(7i32), "{out}");
        assert_eq!(
            error["correlation"],
            serde_json::json!("run://app:bin"),
            "{out}"
        );
        assert_eq!(finished_event(&events)["exit_code"], 7i32, "{out}");
    }

    #[test]
    fn run_multi_json_failure_reports_application_failed() {
        let harness = Harness::new("run-multi-json-fail");
        let inv = invocation(&["run", "//a:bin", "//b:bin", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(0i32), Some(7i32)]);
        let (code, out) = (run.code, run.out);
        assert_eq!(code, 7i32, "{out}");
        let events = json_events(&out);
        assert_eq!(event_codes(&events), ["application_failed"], "{out}");
        let errors = events_of_kind(&events, "error");
        assert_eq!(
            errors[0]["cause"],
            serde_json::json!("application"),
            "{out}"
        );
        assert_eq!(errors[0]["exit_code"], serde_json::json!(7i32), "{out}");
        assert_eq!(
            errors[0]["correlation"],
            serde_json::json!("run://a:bin"),
            "{out}"
        );
        assert_eq!(finished_event(&events)["exit_code"], 7i32, "{out}");
    }

    #[test]
    fn run_app_exit_36_on_a_nearly_full_disk_is_application_failed() {
        for (name, words) in [
            ("run-app-36", &["run", "//app:bin", "--output=json"][..]),
            (
                "run-app-36-multi",
                &["run", "//a:bin", "//b:bin", "--output=json"][..],
            ),
        ] {
            let harness = Harness {
                free_disk_bytes: Some(1 << 20i32),
                ..Harness::new(name)
            };
            let run = harness.probe_with(&invocation(words), &[Some(0i32), Some(36i32)]);
            let (code, out) = (run.code, run.out);
            assert_eq!(code, 36i32, "{out}");
            let events = json_events(&out);
            assert_eq!(
                event_codes(&events),
                ["disk_low", "application_failed"],
                "{out}"
            );
            let errors = events_of_kind(&events, "error");
            assert_eq!(
                errors[0]["cause"],
                serde_json::json!("application"),
                "{out}"
            );
            assert_eq!(errors[0]["exit_code"], serde_json::json!(36i32), "{out}");
            assert_eq!(finished_event(&events)["exit_code"], 36i32, "{out}");
        }
        let harness = Harness {
            free_disk_bytes: Some(1 << 20i32),
            ..Harness::new("run-app-36-text")
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let run = harness.probe_streams(
            &invocation(&["run", "//app:bin"]),
            &[Some(0i32), Some(36i32)],
            &mut out,
            &mut err,
        );
        let err_7 = String::from_utf8(err).expect("stderr");
        assert_eq!(run.code, 36i32, "{err_7}");
        assert!(
            matches!(stderr_diagnostics(&err_7)[..], [("disk_low", _)]),
            "{err_7}"
        );
    }

    #[test]
    fn run_build_exit_36_on_a_nearly_full_disk_is_disk_full() {
        let harness = Harness {
            free_disk_bytes: Some(1 << 20i32),
            ..Harness::new("run-build-36")
        };
        let inv = invocation(&["run", "//app:bin", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(36i32)]);
        assert_eq!(run.launches(), [Launch::new("build", &["//app:bin"], &[])]);
        let (code, out) = (run.code, run.out);
        assert_eq!(code, 36i32, "{out}");
        let events = json_events(&out);
        let errors = events_of_kind(&events, "error");
        assert_eq!(errors.len(), 1, "{out}");
        assert_eq!(errors[0]["code"], serde_json::json!("disk_full"), "{out}");
        assert_eq!(errors[0]["cause"], serde_json::json!("host"), "{out}");
    }

    #[test]
    fn run_launch_and_signal_failures() {
        let mut launch_harness = Harness::new("run-launch");
        launch_harness.io_error = true;
        let (code, _, err) = launch_harness.run(&["run", "//app:bin"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("launch_failed"), "{err}");
        let mut signal_harness = Harness::new("run-signal");
        signal_harness.signalled = true;
        let (code_signal, _, err_signal) = signal_harness.run(&["run", "//app:bin"]);
        assert_eq!(code_signal, 1i32, "{err_signal}");
        assert!(err_signal.contains("bazel_signalled"), "{err_signal}");
    }

    #[test]
    fn run_text_app_exit_names_the_target_and_code() {
        let mut harness = Harness::new("run-app-exit");
        harness.app_code = Some(3i32);
        let (code, _, err) = harness.run(&["run", "//a:bin"]);
        assert_eq!(code, 3i32, "{err}");
        assert!(err.contains("dx: //a:bin exited 3\n"), "{err}");
        assert!(!err.contains("terminated by signal"), "{err}");
        let harness_8 = Harness::new("run-app-ok");
        let (code_7, _, err_5) = harness_8.run(&["run", "//a:bin"]);
        assert_eq!(code_7, 0i32, "{err_5}");
        assert!(!err_5.contains("dx: //a:bin exited"), "{err_5}");
    }

    #[test]
    fn run_signalled_app_exits_128_plus_the_signal_and_stops() {
        let mut harness = Harness::new("run-app-signal");
        harness.app_signal = Some(11i32);
        let (code, _, err) = harness.run(&["run", "//a:bin", "//b:bin"]);
        assert_eq!(code, 139i32, "{err}");
        assert!(
            err.contains("dx: application_failed: bazel run //a:bin terminated by signal 11"),
            "{err}"
        );
        assert!(!err.contains("bazel_signalled"), "{err}");
        assert!(!err.contains("Running run for //b:bin"), "{err}");
        assert_eq!(harness.seen_env.borrow().len(), 2, "build and one app");
    }

    #[test]
    fn run_multi_target_runs_sequential_single_plans() {
        let harness = Harness::new("run-multi");
        let (code, _, err) = harness.run(&["run", "//a:bin", "//b:bin"]);
        assert_eq!(code, 0i32, "{err}");
        assert!(err.contains("Running run for //a:bin"), "{err}");
        assert!(err.contains("Running run for //b:bin"), "{err}");
        let harness_7 = Harness::new("run-multi-args");
        let (code_6, _, err_4) = harness_7.run(&["run", "//a:bin", "//b:bin", "--", "--port=8080"]);
        assert_eq!(code_6, 0i32, "{err_4}");
        assert!(err_4.contains("Running run for //a:bin"), "{err_4}");
        assert!(err_4.contains("Running run for //b:bin"), "{err_4}");
        let harness_6 = Harness::new("run-multi-argv");
        let inv = invocation(&["run", "//a:bin", "//b:bin", "--", "--port=8080"]);
        let run = harness_6.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32);
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//a:bin", "//b:bin"], &[]),
                Launch::new("run", &["//a:bin"], &["--port=8080"]),
                Launch::new("run", &["//b:bin"], &["--port=8080"]),
            ]
        );
        assert!(!run.argv[0].contains(&"--port=8080".to_owned()), "{run:?}");
    }

    #[test]
    fn run_multi_stops_on_first_failure() {
        let harness = Harness {
            bazel_code: 7,
            ..Harness::new("run-multi-fail")
        };
        let inv = invocation(&["run", "//a:bin", "//b:bin"]);
        let run = harness.probe_with(&inv, &[Some(0i32), Some(7i32)]);
        assert_eq!(run.code, 7i32);
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//a:bin", "//b:bin"], &[]),
                Launch::new("run", &["//a:bin"], &[]),
            ]
        );
    }

    #[test]
    fn run_pattern_expands_to_runnables() {
        let harness = Harness::new("run-pattern");
        harness.write_source("demo/BUILD.bazel", "");
        harness
            .query
            .script_stdout("//demo:backend\n//demo:frontend\n");
        harness
            .query
            .script_stdout("@@//demo:backend|True\n@@//demo:frontend|True\n");
        let inv = invocation(&["run", "//demo/..."]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert_eq!(
            run.launches(),
            [
                Launch::new("build", &["//demo:backend", "//demo:frontend"], &[]),
                Launch::new("run", &["//demo:backend"], &[]),
                Launch::new("run", &["//demo:frontend"], &[]),
            ]
        );
    }

    #[test]
    fn run_pattern_without_runnable_is_a_scope_error() {
        let harness = Harness::new("run-pattern-empty");
        harness.write_source("demo/BUILD.bazel", "");
        harness.query.script_stdout("");
        let (code, _, err) = harness.run(&["run", "//demo/..."]);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("no_runnable"), "{err}");
    }

    #[test]
    fn run_profile_flags_reach_bazel_argv() {
        for (words, flag) in [
            (vec!["run", "//app:bin"], "--config=dx_build_dev"),
            (
                vec!["run", "--debug", "//app:bin"],
                "--config=dx_build_debug",
            ),
            (
                vec!["run", "//app:bin", "--release"],
                "--config=dx_build_release",
            ),
        ] {
            let harness = Harness::new("run-profile");
            let inv = invocation(&words);
            let run = harness.probe_with(&inv, &[Some(0i32)]);
            assert_eq!(run.code, 0i32, "{words:?}");
            assert_eq!(
                run.launches(),
                [
                    Launch::new("build", &["//app:bin"], &[]),
                    Launch::new("run", &["//app:bin"], &[]),
                ],
                "{words:?}"
            );
            for argv in &run.argv {
                assert!(
                    argv.contains(&flag.to_owned()),
                    "{words:?} argv missing {flag}: {:?}",
                    run.argv
                );
            }
        }
    }

    #[test]
    fn run_profile_writes_a_trace_for_the_build_only() {
        let harness = Harness::new("run-trace");
        let inv = invocation(&["run", "--timings", "//app:bin"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32);
        let traced = |argv: &Vec<String>| argv.iter().any(|arg| arg.starts_with("--profile="));
        assert!(traced(&run.argv[0]), "{:?}", run.argv);
        assert!(!traced(&run.argv[1]), "{:?}", run.argv);
        assert!(harness.workspace.join(".cache/dx").join("timings").is_dir());
    }

    #[test]
    fn run_ci_apply_executes_with_status() {
        let harness = Harness::new("run-ci-apply");
        let (code, _, err) = harness.run_with_ci(&["run", "//app:bin", "--", "--port=8080"], true);
        assert_eq!(code, 0i32, "{err}");
        assert!(err.contains("Running run for //app:bin"), "{err}");
        let harness_4 = Harness {
            bazel_code: 7,
            ..Harness::new("run-ci-apply-fail")
        };
        let (code_4, _, _) = harness_4.run_with_ci(&["run", "//app:bin"], true);
        assert_eq!(code_4, 7i32);
        let harness_3 = Harness::new("run-ci-apply-json");
        let (code_3, out, err_3) =
            harness_3.run_with_ci(&["run", "//app:bin", "--output=json"], true);
        assert_eq!(code_3, 0i32, "{out}{err_3}");
        let events = json_events(&out);
        let kinds = event_kinds(&events);
        assert_eq!(kinds[0], "command_started");
        assert!(kinds.contains(&"operation"), "{kinds:?}");
        assert_eq!(kinds[kinds.len() - 1], "command_finished");
        let op = event(&events, "operation");
        assert_eq!(op["phase"], serde_json::json!("execute"));
        assert_eq!(op["scope"], serde_json::json!(["//app:bin"]));
        assert_eq!(err_3, "", "{err_3}");
    }

    #[test]
    fn run_ci_keeps_resolution_errors() {
        let harness = Harness::new("run-ci-empty");
        harness.query.script_stdout("//app:two\n//app:one\n");
        harness
            .query
            .script_stdout("@@//app:two|True\n@@//app:one|True\n");
        let (code, _, err) = harness.run_with_ci(&["run"], true);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains("pass one of"), "{err}");
        let harness_2 = Harness::new("run-ci-norunnable");
        harness_2.write_source("pkg/BUILD.bazel", "");
        harness_2.write_source("pkg/a.py", "x = 1\n");
        harness_2
            .query
            .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
        harness_2.query.script_stdout("@@//pkg:lib|False\n");
        let (code_2, _, err_2) = harness_2.run_with_ci(&["run", "pkg/a.py"], true);
        assert_eq!(code_2, 2i32, "{err_2}");
        assert!(err_2.contains("no_runnable"), "{err_2}");
    }
    #[test]
    fn json_multirun_covers_success_and_process_failures() {
        for multiple in [false, true] {
            for scenario in ["success", "exit", "signal", "app_signal", "spawn"] {
                let mut harness = Harness::new("run-json-matrix");
                harness.bazel_code = if scenario == "exit" { 7i32 } else { 0i32 };
                harness.signalled = scenario == "signal";
                harness.app_signal = (scenario == "app_signal").then_some(11i32);
                harness.io_error = scenario == "spawn";
                let mut words = vec!["run", "//a:one", "--output=json"];
                if multiple {
                    words.push("//b:two");
                }
                let (code, out, err) = harness.run(&words);
                let expected = match scenario {
                    "exit" => 7i32,
                    "app_signal" => 139i32,
                    "signal" | "spawn" => 1i32,
                    _ => 0i32,
                };
                assert_eq!(code, expected, "{words:?} {scenario}: {out}{err}");
                let events = json_events(&out);
                assert_eq!(events[0]["event"], "command_started");
                assert_eq!(finished_event(&events)["exit_code"], expected);
                if expected != 0i32 {
                    assert!(events.iter().any(|event| event["event"] == "error"));
                }
                if scenario == "app_signal" {
                    assert_eq!(event_codes(&events), ["application_failed"], "{out}");
                    let errors = events_of_kind(&events, "error");
                    assert_eq!(errors[0]["cause"], "application", "{out}");
                    assert_eq!(errors[0]["exit_code"], 139i32, "{out}");
                    assert_eq!(errors[0]["correlation"], "run://a:one", "{out}");
                    assert_eq!(
                        errors[0]["message"], "bazel run //a:one terminated by signal 11",
                        "{out}"
                    );
                    assert_eq!(harness.seen_env.borrow().len(), 2, "{words:?}");
                }
            }
        }
    }

    #[test]
    fn run_quiet_suppresses_the_plan_summary() {
        for (words, expected) in [
            (vec!["run", "//app:bin"], vec![("run", "//app:bin")]),
            (vec!["run", "//app:bin", "--quiet"], vec![]),
            (vec!["run", "//app:bin", "//app:other", "--quiet"], vec![]),
        ] {
            let harness = Harness::new("run-quiet-summary");
            let (code, _out, err) = harness.run(&words);
            assert_eq!(code, 0i32, "{words:?}: {err}");
            assert_eq!(plan_summaries(&err), expected, "{words:?}: {err}");
        }
    }

    #[test]
    fn run_json_lifecycle_is_the_same_for_one_and_many_targets() {
        for count in [1, 2] {
            for failing in [false, true] {
                let mut harness = Harness::new("run-json-lifecycle");
                harness.bazel_code = if failing { 7i32 } else { 0i32 };
                let mut words = vec!["run", "//a:one", "--output=json"];
                if count == 2 {
                    words.push("//b:two");
                }
                let (code, out, err) = harness.run(&words);
                assert_eq!(
                    code,
                    if failing { 7i32 } else { 0i32 },
                    "{words:?}: {out}{err}"
                );
                let events: Vec<serde_json::Value> = out
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("event"))
                    .collect();
                assert_eq!(events[0]["event"], "command_started");
                let operations = events
                    .iter()
                    .filter(|event| event["event"] == "operation")
                    .count();
                assert_eq!(operations, count, "{out}");
                let last = events.last().expect("finished");
                assert_eq!(last["event"], "command_finished");
                assert_eq!(last["exit_code"], code);
            }
        }
    }
}

use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::app_events::{
    application_failed_event, emit_target_operation, target_correlation,
};
use dx_exec_core::common::{
    AppExit, Env, Failure, app_exited_line, app_signalled_line, bazel_exit_event,
    bazel_failure_code, emit_built, emit_event, kept_child, pre_exec, report_failure,
    resolve_failed, run_bazel, run_bazel_app, run_bazel_app_withdrawable, run_bazel_withdrawable,
};
use dx_exec_core::failure::report_bazel_next;
use dx_exec_reports::lock_tools::{incompatible_keys, label_key};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started, notice_event,
};
use dx_plan::args::Invocation;
use dx_plan::plan::{BuildPlan, plan_run, plan_run_build, run_probe};
use dx_plan::resolve::{QueryRunner, is_test, resolve_run};
use std::io::Write;
use std::path::Path;

const CORRELATION: &str = "run";
const WITHDRAW_SIGNAL: i32 = 15;

#[derive(Clone, Copy)]
struct Launcher<'input> {
    invocation: &'input Invocation,
    run_id: &'input str,
    runner: &'input dyn dx_process::Runner,
    withdraw: Option<&'input dyn Fn() -> bool>,
    workspace: &'input Path,
}

impl Launcher<'_> {
    fn launch(
        &self,
        out: &mut dyn Write,
        err: &mut dyn Write,
        argv: &[String],
    ) -> Result<Option<i32>, i32> {
        match self.withdraw {
            Some(withdraw) => run_bazel_withdrawable(
                self.invocation,
                out,
                err,
                self.workspace,
                self.runner,
                argv,
                withdraw,
            ),
            None => run_bazel(
                self.invocation,
                out,
                err,
                self.workspace,
                self.runner,
                argv,
                &[],
            )
            .map(Some),
        }
    }

    fn launch_app(
        &self,
        out: &mut dyn Write,
        err: &mut dyn Write,
        argv: &[String],
    ) -> Result<Option<AppExit>, i32> {
        match self.withdraw {
            Some(withdraw) => run_bazel_app_withdrawable(
                self.invocation,
                out,
                err,
                self.workspace,
                self.runner,
                argv,
                withdraw,
            ),
            None => run_bazel_app(
                self.invocation,
                out,
                err,
                self.workspace,
                self.runner,
                argv,
                &[],
            )
            .map(Some),
        }
    }

    fn plan(
        &self,
        out: &mut dyn Write,
        err: &mut dyn Write,
        target: &str,
    ) -> Result<BuildPlan, i32> {
        let invocation = self.invocation;
        plan_run(
            target,
            &invocation.quiet_bazel_options(),
            invocation.app_args(),
            invocation.build_mode(),
            &invocation.bazel_startup_options,
        )
        .map_err(|error| pre_exec(invocation.output, out, err, &error.to_string()))
    }

    fn prebuild(
        &self,
        out: &mut dyn Write,
        err: &mut dyn Write,
        targets: &[String],
    ) -> Option<i32> {
        let invocation = self.invocation;
        let json = invocation.output == OutputMode::Json;
        let mut options = invocation.quiet_bazel_options();
        let trace = match super::start_profile(
            invocation,
            self.workspace,
            self.run_id,
            &mut options,
            out,
            err,
        ) {
            Ok(trace) => trace,
            Err(exit) => return Some(exit),
        };
        let plan = match plan_run_build(
            targets,
            &options,
            invocation.build_mode(),
            &invocation.bazel_startup_options,
        ) {
            Ok(plan) => plan,
            Err(error) => return Some(pre_exec(invocation.output, out, err, &error.to_string())),
        };
        let launched = self.launch(out, err, &plan.argv);
        let code = match launched {
            Ok(Some(code)) => code,
            Ok(None) => return Some(withdrawn(invocation, out, err)),
            Err(exit) => return Some(exit),
        };
        if let Some(trace) = trace.as_ref()
            && let Err(exit) =
                super::announce_profile(invocation, self.workspace, out, err, trace, None, None)
        {
            return Some(kept_child(err, code, exit));
        }
        if code == 0i32 {
            return None;
        }
        if json {
            if let Err(exit) = emit_built(
                out,
                bazel_exit_event(
                    bazel_failure_code(code),
                    &format!(
                        "bazel build {} exited {code} (see stderr diagnostics)",
                        targets.join(" ")
                    ),
                    code,
                    "execute",
                ),
            ) {
                return Some(kept_child(err, code, exit));
            }
            if let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
            {
                return Some(kept_child(err, code, exit));
            }
        } else {
            report_bazel_next(err, code);
        }
        Some(code)
    }
}

pub(crate) fn execute_run(invocation: &Invocation, env: Env<'_>) -> i32 {
    run_app(invocation, env, None)
}

#[inline]
#[must_use]
pub fn execute_run_until(
    invocation: &Invocation,
    env: Env<'_>,
    withdraw: &dyn Fn() -> bool,
) -> i32 {
    run_app(invocation, env, Some(withdraw))
}

fn run_app(invocation: &Invocation, env: Env<'_>, withdraw: Option<&dyn Fn() -> bool>) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        pid,
        nonce,
        out,
        err,
        ..
    } = env;
    let targets = match resolve_run(
        &invocation.targets,
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
    ) {
        Ok(targets) => targets,
        Err(error) => {
            return resolve_failed(invocation.output, out, err, &error);
        }
    };
    let skipped = if targets.len() > 1 {
        match incompatible_targets(invocation, query_runner, workspace, &targets) {
            Ok(skipped) => skipped,
            Err(message) => return pre_exec(invocation.output, out, err, &message),
        }
    } else {
        Vec::new()
    };
    let runnable: Vec<String> = targets
        .iter()
        .filter(|target| !skipped.contains(target))
        .cloned()
        .collect();
    if runnable.is_empty() {
        let message = format!(
            "every run target is incompatible with this platform: {}",
            targets.join(" ")
        );
        return report_failure(
            invocation.output,
            out,
            err,
            &Failure::new(
                ErrorCode::InvalidScope,
                &message,
                dx_process::pre_exec_code(),
            ),
        );
    }
    let run_id = dx_plan::plan::run_id(pid, nonce, temp_dir);
    let launcher = Launcher {
        invocation,
        run_id: &run_id,
        runner,
        withdraw,
        workspace,
    };
    let mut notices: Vec<NoticeEvent> = skipped
        .iter()
        .map(|target| {
            let message = format!("skipped {target}: incompatible with this platform");
            NoticeEvent::info(NoticeCode::TargetsSkipped, message)
        })
        .collect();
    if let ([], [target]) = (invocation.targets.as_slice(), runnable.as_slice()) {
        match is_test(
            target,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        ) {
            Ok(true) => notices.push(NoticeEvent::info(
                NoticeCode::OnlyTestRuns,
                format!("this workspace has no program to run, only the test {target}: running it"),
            )),
            Ok(false) => {}
            Err(error) => return resolve_failed(invocation.output, out, err, &error),
        }
    }
    run_targets(&launcher, out, err, &runnable, &notices)
}

fn incompatible_targets(
    invocation: &Invocation,
    query: &dyn QueryRunner,
    workspace: &Path,
    targets: &[String],
) -> Result<Vec<String>, String> {
    let plan = run_probe(
        targets,
        &invocation.quiet_bazel_options(),
        invocation.build_mode(),
        &invocation.bazel_startup_options,
    )
    .map_err(|error| error.to_string())?;
    let Ok(result) = query.run_query(&plan.argv, workspace) else {
        return Ok(Vec::new());
    };
    let incompatible = incompatible_keys(&String::from_utf8_lossy(&result.stdout));
    Ok(targets
        .iter()
        .filter(|target| label_key(target).is_some_and(|key| incompatible.contains(&key)))
        .cloned()
        .collect())
}

fn report_notices(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    notices: &[NoticeEvent],
) -> Result<(), i32> {
    for notice in notices {
        match output {
            OutputMode::Json => emit_built(out, notice_event(notice))?,
            OutputMode::Text { quiet: _quiet } => {
                dx_output::write_stderr(err, format_args!("dx: {}\n", notice.message));
            }
            OutputMode::Diff => {}
        }
    }
    Ok(())
}

fn withdrawn(invocation: &Invocation, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let code = dx_process::interrupted_code(WITHDRAW_SIGNAL);
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
    {
        return kept_child(err, code, exit);
    }
    code
}

fn finish_run(
    invocation: &Invocation,
    out: &mut dyn Write,
    err: &mut dyn Write,
    failed: Option<&str>,
    exit: AppExit,
) -> i32 {
    let AppExit { code, signal } = exit;
    if invocation.output != OutputMode::Json {
        if let Some(target) = failed {
            match signal {
                Some(signo) => app_signalled_line(err, target, signo),
                None => app_exited_line(err, target, code),
            }
        }
        return code;
    }
    if let Some(target) = failed
        && let Err(stop) = emit_built(
            out,
            application_failed_event(
                target,
                &target_correlation(CORRELATION, target),
                code,
                signal,
            ),
        )
    {
        return kept_child(err, code, stop);
    }
    if let Err(stop) = emit_event(out, &command_finished(code, &FinishedCounts::default())) {
        return kept_child(err, code, stop);
    }
    code
}

fn run_targets(
    launcher: &Launcher<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    targets: &[String],
    notices: &[NoticeEvent],
) -> i32 {
    let invocation = launcher.invocation;
    let json = invocation.output == OutputMode::Json;
    let mut plans = Vec::with_capacity(targets.len());
    for target in targets {
        match launcher.plan(out, err, target) {
            Ok(plan) => plans.push(plan),
            Err(exit) => return exit,
        }
    }
    if json {
        if let Err(exit) = emit_built(out, command_started(invocation.command.name(), "default")) {
            return exit;
        }
        for target in targets {
            if let Err(exit) = emit_target_operation(
                out,
                invocation.command.name(),
                target,
                &target_correlation(CORRELATION, target),
            ) {
                return exit;
            }
        }
    }
    if let Err(exit) = report_notices(invocation.output, out, err, notices) {
        return exit;
    }
    if let Some(code) = launcher.prebuild(out, err, targets) {
        return code;
    }
    for (target, plan) in targets.iter().zip(&plans) {
        if !json && !invocation.quiet {
            dx_output::write_stderr(err, format_args!("{}\n", plan.summary));
        }
        let app = match launcher.launch_app(out, err, &plan.argv) {
            Ok(Some(app)) => app,
            Ok(None) => return withdrawn(invocation, out, err),
            Err(exit) => return exit,
        };
        if app.code != 0i32 {
            return finish_run(invocation, out, err, Some(target), app);
        }
    }
    let success = AppExit {
        code: 0,
        signal: None,
    };
    finish_run(invocation, out, err, None, success)
}
