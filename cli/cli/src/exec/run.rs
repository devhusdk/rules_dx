#[cfg(test)]
mod tests {
    use super::super::test_support::{
        Harness, ProbeRun, event, event_kinds, events_of_kind, graph_rule, invocation, json_events,
    };
    use super::*;
    use core::cell::RefCell;
    use dx_exec_core::failure::Failure;
    use dx_output::validation;
    use dx_plan::args::Command;
    use dx_plan::args::ReportRequest;
    use dx_plan::args::parse;
    use dx_plan::plan::BAZEL_SETTINGS;
    use dx_plan::resolve::ResolveError;
    use dx_plan::slots;
    use dx_plan::slots::Gate;
    use dx_plan::slots::SLOT_ENV_VAR;
    use std::fs;
    use std::io;
    use std::path::PathBuf;

    type Seen = Vec<(Vec<String>, bool, bool)>;

    struct SlotRunner {
        codes: Vec<i32>,
        dir: PathBuf,
        seen: RefCell<Seen>,
    }

    impl dx_process::Runner for SlotRunner {
        fn run(
            &self,
            argv: &[String],
            _cwd: &Path,
            env: &[(&str, &str)],
        ) -> io::Result<dx_process::ChildStatus> {
            let busy = !crate::test_support::slot_settles_free(&self.dir, 1);
            let launch = self.seen.borrow().len();
            let marked = env.contains(&(SLOT_ENV_VAR, "1"));
            self.seen.borrow_mut().push((argv.to_vec(), busy, marked));
            Ok(dx_process::ChildStatus::exited(
                self.codes[launch.min(self.codes.len() - 1)],
            ))
        }
    }

    #[test]
    fn run_correlation_is_always_valid() {
        assert_eq!(run_correlation("//app:bin"), "run://app:bin");
        let long = format!("//{}:bin", "a".repeat(200));
        for target in ["@repo//x", "@repo//x:y+z", "//app:bin~tag", long.as_str()] {
            let correlation = run_correlation(target);
            validation::check_correlation(&correlation)
                .unwrap_or_else(|error| panic!("{target}: {error:?}"));
            assert!(correlation.starts_with("run:"), "{correlation}");
        }
        assert_eq!(
            run_correlation("@repo//x").strip_prefix("run:_repo//x-"),
            dx_digest::sha256_hex(b"@repo//x").get(..16)
        );
        assert_ne!(run_correlation("@a//x"), run_correlation("+a//x"));
    }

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
        validation::check_correlation(correlation).expect("valid correlation");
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
        assert_eq!(run.argv.len(), 2, "{run:?}");
        assert!(run.argv[0].contains(&"build".to_owned()), "{run:?}");
        assert!(!run.argv[0].contains(&"--apply".to_owned()), "{run:?}");
        assert!(run.argv[1].contains(&"run".to_owned()), "{run:?}");
        assert!(run.argv[1].contains(&"--apply".to_owned()), "{run:?}");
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
        assert_eq!(run.argv.len(), 2, "{run:?}");
        let build_options = option_slice(&run.argv[0], "build");
        let run_options = option_slice(&run.argv[1], "run");
        assert_eq!(build_options, run_options, "{run:?}");
        let jobs = build_options.iter().position(|word| word == "--jobs=4");
        let config = build_options.iter().position(|word| word == "--config=ci");
        assert!(jobs.is_some() && jobs < config, "{build_options:?}");
        assert!(!run.argv[0].contains(&"--port=8080".to_owned()), "{run:?}");
        let separator = run.argv[1].iter().position(|word| word == "--");
        assert_eq!(separator, Some(run.argv[1].len() - 2), "{run:?}");
        assert_eq!(run.argv[1].last(), Some(&"--port=8080".to_owned()));
    }

    #[test]
    fn run_rejects_a_startup_bazel_option_before_launching() {
        let harness = Harness::new("run-bazel-option-startup");
        let inv = invocation(&["run", "--bazel-option=--output_base=/x", "//app:bin"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 2i32, "{run:?}");
        assert!(run.argv.is_empty(), "{run:?}");
    }

    fn run_under_gate(name: &str, words: &[&str], codes: &[i32]) -> (i32, Seen, String) {
        let harness = Harness::new(name);
        let scratch = dx_test_scratch::scratch("dx-run-slot-").unwrap();
        let dir = scratch.path().join("slots");
        let runner = SlotRunner {
            codes: codes.to_vec(),
            dir: dir.clone(),
            seen: RefCell::new(Vec::new()),
        };
        let gate = Gate::new(dir, 1, "run-tree".to_owned(), true);
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = slots::with_gate(Some(gate), || {
            crate::exec::execute(
                &invocation(words),
                harness.env_with(&runner, &mut out, &mut err),
            )
        });
        (
            code,
            runner.seen.into_inner(),
            String::from_utf8(out).expect("stdout"),
        )
    }

    #[test]
    fn run_builds_under_a_slot_and_starts_the_app_without_it() {
        let (code, seen, out) = run_under_gate(
            "run-slot",
            &["run", "//app:bin", "--output=json", "--", "--port=8080"],
            &[0i32],
        );
        assert_eq!(code, 0i32, "{out}");
        assert_eq!(seen.len(), 2, "{seen:?}");
        let (build, build_busy, build_marked) = (&seen[0].0, seen[0].1, seen[0].2);
        assert!(build.contains(&"build".to_owned()), "{build:?}");
        assert!(build.contains(&"//app:bin".to_owned()), "{build:?}");
        assert!(!build.contains(&"--port=8080".to_owned()), "{build:?}");
        assert!(build_busy, "the build holds the slot");
        assert!(build_marked, "the build sees the held slot");
        let (run, run_busy, run_marked) = (&seen[1].0, seen[1].1, seen[1].2);
        assert!(run.contains(&"run".to_owned()), "{run:?}");
        assert!(run.contains(&"--port=8080".to_owned()), "{run:?}");
        assert!(!run_busy, "the app runs without a slot");
        assert!(!run_marked, "the app sees no held slot");
        for setting in BAZEL_SETTINGS {
            assert!(build.contains(&setting.to_owned()), "{build:?}");
            assert!(run.contains(&setting.to_owned()), "{run:?}");
        }
        let events = json_events(&out);
        let kinds = event_kinds(&events);
        assert_eq!(kinds[0], "command_started", "{kinds:?}");
        assert_eq!(kinds[kinds.len() - 1], "command_finished", "{kinds:?}");
    }

    #[test]
    fn run_build_failure_under_a_slot_skips_the_app() {
        let (code, seen, out) = run_under_gate(
            "run-slot-fail",
            &["run", "//app:bin", "--output=json"],
            &[1i32],
        );
        assert_eq!(code, 1i32, "{out}");
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].0.contains(&"build".to_owned()), "{seen:?}");
        let events = json_events(&out);
        assert_eq!(
            event(&events, "error")["code"],
            serde_json::json!("bazel_failed"),
            "{out}"
        );
        assert_eq!(
            events.last().expect("finished")["exit_code"],
            serde_json::json!(1i32),
            "{out}"
        );
    }

    #[test]
    fn run_build_failure_without_a_slot_reports_bazel_failed() {
        for words in [
            &["run", "//app:bin", "--output=json"][..],
            &["run", "//a:bin", "//b:bin", "--output=json"][..],
        ] {
            let harness = Harness::new("run-build-fail");
            let run = harness.probe_with(&invocation(words), &[Some(1i32)]);
            assert_eq!(run.code, 1i32, "{words:?}: {run:?}");
            assert_eq!(run.argv.len(), 1, "{words:?}: {run:?}");
            assert!(run.argv[0].contains(&"build".to_owned()), "{run:?}");
            let events = json_events(&run.out);
            assert_eq!(
                event(&events, "error")["code"],
                serde_json::json!("bazel_failed"),
                "{}",
                run.out
            );
            assert!(!run.out.contains("application_failed"), "{}", run.out);
            let finished = events.last().expect("finished");
            assert_eq!(finished["event"], serde_json::json!("command_finished"));
            assert_eq!(
                finished["exit_code"],
                serde_json::json!(1i32),
                "{}",
                run.out
            );
            assert!(
                harness
                    .seen_env
                    .borrow()
                    .iter()
                    .all(|env| env.iter().all(|entry| entry.0 != SLOT_ENV_VAR)),
                "{words:?}"
            );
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
        assert!(probe[0].contains(&"cquery".to_owned()), "{probe:?}");
        assert!(probe[0].contains(&"--keep_going".to_owned()), "{probe:?}");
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
        assert_eq!(run.argv.len(), 2, "{run:?}");
        for argv in &run.argv {
            assert!(argv.contains(&"//a:bin".to_owned()), "{run:?}");
            assert!(!argv.contains(&"//b:bin".to_owned()), "{run:?}");
            assert!(!argv.contains(&"//c:bin".to_owned()), "{run:?}");
        }
    }

    #[test]
    fn run_skips_the_windows_updates_of_a_target_windows_cannot_build() {
        let harness = Harness::new("run-skip-not-windows");
        harness.query.script_stdout(concat!(
            "@@//rust/tests:lint_not_windows_lint_update bazel-out/k8-fastbuild/bin/rust/tests/lint_not_windows_lint_update\n",
            "@@//rust/tests:lint_not_windows_macos_arm64_lint_update bazel-out/k8-fastbuild/bin/rust/tests/lint_not_windows_macos_arm64_lint_update\n",
            "@@//rust/tests:lint_not_windows_windows_arm64_lint_update incompatible\n",
            "@@//rust/tests:lint_not_windows_windows_x86_64_lint_update incompatible\n",
        ));
        let (run, err) = probe_skips(
            &harness,
            &[
                "run",
                "//rust/tests:lint_not_windows_lint_update",
                "//rust/tests:lint_not_windows_macos_arm64_lint_update",
                "//rust/tests:lint_not_windows_windows_arm64_lint_update",
                "//rust/tests:lint_not_windows_windows_x86_64_lint_update",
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
                "dx: skipped //rust/tests:lint_not_windows_windows_arm64_lint_update: incompatible with this platform",
                "dx: skipped //rust/tests:lint_not_windows_windows_x86_64_lint_update: incompatible with this platform",
            ],
            "{err}"
        );
        let windows = [
            "//rust/tests:lint_not_windows_windows_arm64_lint_update".to_owned(),
            "//rust/tests:lint_not_windows_windows_x86_64_lint_update".to_owned(),
        ];
        assert_eq!(run.argv.len(), 3, "{run:?}");
        for argv in &run.argv {
            assert!(!windows.iter().any(|label| argv.contains(label)), "{run:?}");
        }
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
    fn run_file_without_runnable_is_operational() {
        let harness = Harness::new("run-norunnable");
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/a.py", "x = 1\n");
        harness
            .query
            .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
        harness.query.script_stdout("@@//pkg:lib|False\n");
        let (code, _, err) = harness.run(&["run", "pkg/a.py"]);
        assert_eq!(code, 1i32, "{err}");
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
            assert_eq!(Failure::resolve(&error).code, code);
        }
    }

    #[test]
    fn run_ambiguous_is_operational() {
        let harness = Harness::new("run-amb");
        fs::create_dir_all(harness.workspace.join("app")).expect("dir");
        harness.query.script_stdout("//app:two\n//app:one\n");
        harness
            .query
            .script_stdout("@@//app:two|True\n@@//app:one|True\n");
        let (code, _, err) = harness.run(&["run", "app"]);
        assert_eq!(code, 1i32, "{err}");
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
        assert!(!out.contains("bazel_failed"), "{out}");
        let events = json_events(&out);
        let error = event(&events, "error");
        assert_eq!(
            error["code"],
            serde_json::json!("application_failed"),
            "{out}"
        );
        assert_eq!(error["cause"], serde_json::json!("application"), "{out}");
        assert_eq!(error["status"], serde_json::json!(7i32), "{out}");
        assert_eq!(
            error["correlation"],
            serde_json::json!("run://app:bin"),
            "{out}"
        );
        assert!(out.contains("command_finished"), "{out}");
        assert!(out.contains("\"exit_code\":7"), "{out}");
    }

    #[test]
    fn run_multi_json_failure_reports_application_failed() {
        let harness = Harness::new("run-multi-json-fail");
        let inv = invocation(&["run", "//a:bin", "//b:bin", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(0i32), Some(7i32)]);
        let (code, out) = (run.code, run.out);
        assert_eq!(code, 7i32, "{out}");
        assert!(!out.contains("bazel_failed"), "{out}");
        let events = json_events(&out);
        let errors = events_of_kind(&events, "error");
        assert_eq!(errors.len(), 1, "{out}");
        assert_eq!(
            errors[0]["code"],
            serde_json::json!("application_failed"),
            "{out}"
        );
        assert_eq!(
            errors[0]["cause"],
            serde_json::json!("application"),
            "{out}"
        );
        assert_eq!(errors[0]["status"], serde_json::json!(7i32), "{out}");
        assert_eq!(
            errors[0]["correlation"],
            serde_json::json!("run://a:bin"),
            "{out}"
        );
        let finished = events.last().expect("finished");
        assert_eq!(
            finished["event"],
            serde_json::json!("command_finished"),
            "{out}"
        );
        assert_eq!(finished["exit_code"], serde_json::json!(7i32), "{out}");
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
            assert!(!out.contains("disk_full"), "{out}");
            let events = json_events(&out);
            let errors = events_of_kind(&events, "error");
            assert_eq!(errors.len(), 1, "{out}");
            assert_eq!(
                errors[0]["code"],
                serde_json::json!("application_failed"),
                "{out}"
            );
            assert_eq!(
                errors[0]["cause"],
                serde_json::json!("application"),
                "{out}"
            );
            assert_eq!(errors[0]["status"], serde_json::json!(36i32), "{out}");
            let notices: Vec<_> = events_of_kind(&events, "notice")
                .into_iter()
                .filter(|notice| notice["code"] == "disk_low")
                .collect();
            assert_eq!(notices.len(), 1, "{out}");
            let finished = events.last().expect("finished");
            assert_eq!(finished["exit_code"], serde_json::json!(36i32), "{out}");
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
        assert!(!err_7.contains("disk_full"), "{err_7}");
        assert_eq!(err_7.matches("disk_low").count(), 1, "{err_7}");
    }

    #[test]
    fn run_build_exit_36_on_a_nearly_full_disk_is_disk_full() {
        let harness = Harness {
            free_disk_bytes: Some(1 << 20i32),
            ..Harness::new("run-build-36")
        };
        let inv = invocation(&["run", "//app:bin", "--output=json"]);
        let run = harness.probe_with(&inv, &[Some(36i32)]);
        let (code, out) = (run.code, run.out);
        assert_eq!(code, 36i32, "{out}");
        assert_eq!(run.argv.len(), 1, "{:?}", run.argv);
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
        assert_eq!(run.argv.len(), 3, "{run:?}");
        assert!(run.argv[0].contains(&"build".to_owned()), "{run:?}");
        assert!(run.argv[0].contains(&"//a:bin".to_owned()), "{run:?}");
        assert!(run.argv[0].contains(&"//b:bin".to_owned()), "{run:?}");
        assert!(!run.argv[0].contains(&"--port=8080".to_owned()), "{run:?}");
        for argv in &run.argv[1..] {
            assert!(argv.contains(&"--port=8080".to_owned()), "{argv:?}");
        }
        assert!(run.argv[1].contains(&"//a:bin".to_owned()), "{run:?}");
        assert!(run.argv[2].contains(&"//b:bin".to_owned()), "{run:?}");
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
        assert_eq!(run.argv.len(), 2, "{run:?}");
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
        assert_eq!(run.argv.len(), 3, "{run:?}");
        assert!(run.argv[0].contains(&"build".to_owned()), "{run:?}");
        assert!(
            run.argv[1].contains(&"//demo:backend".to_owned()),
            "{run:?}"
        );
        assert!(
            run.argv[2].contains(&"//demo:frontend".to_owned()),
            "{run:?}"
        );
    }

    #[test]
    fn run_pattern_without_runnable_is_operational() {
        let harness = Harness::new("run-pattern-empty");
        harness.write_source("demo/BUILD.bazel", "");
        harness.query.script_stdout("");
        let (code, _, err) = harness.run(&["run", "//demo/..."]);
        assert_eq!(code, 1i32, "{err}");
        assert!(err.contains("no_runnable"), "{err}");
    }

    fn run_invocation(
        command: Command,
        output: OutputMode,
        reports: Vec<ReportRequest>,
    ) -> Invocation {
        let mut invocation = crate::test_support::parsed(&["run", "//app:bin"]);
        invocation.command = command;
        invocation.output = output;
        invocation.reports = reports;
        invocation
    }

    #[test]
    fn run_manual_invocations_cover_defense_branches() {
        let harness = Harness::new("run-manual-report");
        let inv = run_invocation(
            Command::Run,
            OutputMode::Text { quiet: false },
            vec![ReportRequest {
                format: "junit".to_owned(),
                destination: "out.xml".to_owned(),
            }],
        );
        let (code, _, err) = harness.execute_with(&inv, &harness.runner());
        assert_eq!(code, 2i32, "{err}");

        let harness_5 = Harness::new("run-manual-json");
        let inv_2 = run_invocation(Command::Run, OutputMode::Json, Vec::new());
        let (code_5, out, _) = harness_5.execute_with(&inv_2, &harness_5.runner());
        assert_eq!(code_5, 0i32, "{out}");
        assert!(out.contains("command_started"), "{out}");
        assert!(out.contains("command_finished"), "{out}");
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
            assert_eq!(run.argv.len(), 2, "{words:?}");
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
        assert!(harness.workspace.join(".dx/local").join("timings").is_dir());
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
        assert_eq!(code_2, 1i32, "{err_2}");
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
                let events: Vec<serde_json::Value> = out
                    .lines()
                    .map(|line| serde_json::from_str(line).expect("event"))
                    .collect();
                assert_eq!(events[0]["event"], "command_started");
                assert_eq!(events.last().expect("finished")["exit_code"], expected);
                if expected != 0i32 {
                    assert!(events.iter().any(|event| event["event"] == "error"));
                }
                if scenario == "app_signal" {
                    let errors = events_of_kind(&events, "error");
                    assert_eq!(errors.len(), 1, "{out}");
                    assert_eq!(errors[0]["code"], "application_failed", "{out}");
                    assert_eq!(errors[0]["cause"], "application", "{out}");
                    assert_eq!(errors[0]["status"], 139i32, "{out}");
                    assert_eq!(errors[0]["correlation"], "run://a:one", "{out}");
                    assert_eq!(
                        errors[0]["message"], "bazel run //a:one terminated by signal 11",
                        "{out}"
                    );
                    assert!(!out.contains("bazel_signalled"), "{out}");
                    assert_eq!(harness.seen_env.borrow().len(), 2, "{words:?}");
                }
            }
        }
    }

    #[test]
    fn run_quiet_suppresses_the_plan_summary() {
        for (words, expected) in [
            (vec!["run", "//app:bin"], 1),
            (vec!["run", "//app:bin", "--quiet"], 0),
            (vec!["run", "//app:bin", "//app:other", "--quiet"], 0),
        ] {
            let harness = Harness::new("run-quiet-summary");
            let (code, _out, err) = harness.run(&words);
            assert_eq!(code, 0i32, "{words:?}: {err}");
            assert_eq!(
                err.matches("Running run for").count(),
                expected,
                "{words:?}: {err}"
            );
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
                let operations: Vec<&serde_json::Value> = events
                    .iter()
                    .filter(|event| event["event"] == "operation")
                    .collect();
                assert_eq!(operations.len(), count, "{out}");
                let last = events.last().expect("finished");
                assert_eq!(last["event"], "command_finished");
                assert_eq!(last["exit_code"], code);
            }
        }
    }
}

use super::lock_tools::{incompatible_keys, label_key};
use dx_exec_core::common::{
    AppExit, CODE_APPLICATION_FAILED, CODE_INVALID_ARGUMENTS, CODE_TARGETS_SKIPPED, Env, Failure,
    app_exited_line, app_signalled_line, bazel_exit_event, bazel_failure_code, emit_built,
    emit_event, kept_child, pre_exec, report_dx_error, report_failure, resolve_failed, run_bazel,
    run_bazel_app, run_bazel_app_withdrawable, run_bazel_withdrawable,
};
use dx_exec_core::failure;
use dx_exec_core::failure::CODE_INVALID_SCOPE;
use dx_output::validation;
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started, notice_event,
    operation_event,
};
use dx_plan::args::Invocation;
use dx_plan::plan::{BuildPlan, plan_run, plan_run_build, run_probe};
use dx_plan::reports::plan_reports;
use dx_plan::resolve::{QueryRunner, resolve_run};
use dx_plan::slots::Phase;
use std::io::Write;
use std::path::Path;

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
        let mut phase = Phase::new(invocation.command);
        if let Err(stop) = phase.need(true, &mut *err, &mut *out) {
            return Some(failure::slot_stop(invocation.output, out, err, stop));
        }
        let mut options = invocation.quiet_bazel_options();
        let trace = if invocation.timings {
            match super::workflow::prepare_trace(self.workspace, self.run_id) {
                Ok(path) => {
                    options.push(format!("--profile={path}"));
                    options.push("--experimental_collect_local_sandbox_action_metrics".to_owned());
                    Some(path)
                }
                Err(error) => {
                    return Some(report_dx_error(
                        invocation.output,
                        out,
                        err,
                        CODE_INVALID_ARGUMENTS,
                        &error,
                    ));
                }
            }
        } else {
            None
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
        let held = phase.slot().map(|slot| slot.runner(self.runner));
        let runner: &dyn dx_process::Runner = match held.as_ref() {
            Some(held_runner) => held_runner,
            None => self.runner,
        };
        let builder = Launcher { runner, ..*self };
        let launched = builder.launch(out, err, &plan.argv);
        drop(phase);
        let code = match launched {
            Ok(Some(code)) => code,
            Ok(None) => return Some(withdrawn(invocation, out, err)),
            Err(exit) => return Some(exit),
        };
        if let Some(trace) = trace.as_ref()
            && let Err(exit) = super::workflow::announce_profile(
                invocation,
                self.workspace,
                out,
                err,
                trace,
                None,
                None,
            )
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
        }
        Some(code)
    }
}

pub(crate) fn execute_run(invocation: &Invocation, env: Env<'_>) -> i32 {
    run_app(invocation, env, None)
}

pub(crate) fn execute_run_until(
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
        ci: _ci,
        audit_today: _audit_today,
        actions: _actions,
        proc_root: _proc_root,
        edit_commit_json: _edit_commit_json,
    } = env;
    let planned_reports = match plan_reports(
        workspace,
        invocation.command,
        &invocation.reports,
        &invocation.output,
    ) {
        Ok(planned) => planned,
        Err(error) => return pre_exec(invocation.output, out, err, &error.to_string()),
    };
    debug_assert!(planned_reports.is_empty(), "dx run takes no --report");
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
            &Failure::new(CODE_INVALID_SCOPE, &message, dx_process::pre_exec_code()),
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
    run_targets(&launcher, out, err, &runnable, &skipped)
}

/// A probe that cannot start or exits nonzero skips nothing: the build that follows reports the real error.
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

fn report_skipped(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    skipped: &[String],
) -> Result<(), i32> {
    for target in skipped {
        let message = format!("skipped {target}: incompatible with this platform");
        match output {
            OutputMode::Json => emit_built(
                out,
                notice_event(&NoticeEvent::info(CODE_TARGETS_SKIPPED, message)),
            )?,
            OutputMode::Text { quiet: _quiet } => {
                dx_output::write_stderr(err, format_args!("dx: {message}\n"));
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

fn run_correlation(target: &str) -> String {
    let plain = format!("run:{target}");
    if validation::check_correlation(&plain).is_ok() {
        return plain;
    }
    let mapped: String = target
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | ':' | '.' | '-') {
                ch
            } else {
                '_'
            }
        })
        .take(128usize.saturating_sub("run:-".len()).saturating_sub(16))
        .collect();
    let digest: String = dx_digest::sha256_hex(target.as_bytes())
        .chars()
        .take(16)
        .collect();
    format!("run:{mapped}-{digest}")
}

fn emit_run_operations(out: &mut dyn Write, command: &str, targets: &[String]) -> Result<(), i32> {
    use dx_output::with_correlation;
    for target in targets {
        let scope = [target.clone()];
        let correlation = run_correlation(target);
        let event = operation_event(command, "execute", Some(&scope))
            .map(|event| with_correlation(event.clone(), &correlation).unwrap_or(event));
        emit_built(out, event)?;
    }
    Ok(())
}

fn application_failed_event(
    target: &str,
    code: i32,
    signal: Option<i32>,
) -> Result<serde_json::Value, dx_output::OutputError> {
    let message = match signal {
        Some(signo) => format!("bazel run {target} terminated by signal {signo}"),
        None => format!("bazel run {target} exited {code} (see stderr diagnostics)"),
    };
    let event = bazel_exit_event(CODE_APPLICATION_FAILED, &message, code, "execute")?;
    Ok(dx_output::with_correlation(event.clone(), &run_correlation(target)).unwrap_or(event))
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
        && let Err(stop) = emit_built(out, application_failed_event(target, code, signal))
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
    skipped: &[String],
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
        if let Err(exit) = emit_run_operations(out, invocation.command.name(), targets) {
            return exit;
        }
    }
    if let Err(exit) = report_skipped(invocation.output, out, err, skipped) {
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
