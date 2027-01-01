mod fixture;

#[cfg(test)]
mod tests {
    use crate::fixture::{
        BAZEL, DIRECTIVE, FINISHED, Fixture, assert_fails, columns, fixture, report_of, rerun_step,
        step, step_of, until_hung,
    };
    use core::time::Duration;
    use dx_testing::{read_json, shell_script};
    use outside_repos::{
        ExpectFindings, FailedBuild, FailedTest, UnmaskedFinding, UserMove, UserStep,
    };
    use serde_json::{Value, json};
    use std::path::PathBuf;

    const FINDING: &str = r#"{"event":"diagnostic","severity":"warning","tool":"ruff","message":"unused import","path":"greeter.py","correlation":"check/lint"}"#;

    const LINT: &str = r#"{"event":"phase_finished","phase":"lint","correlation":"check/lint","exit_code":1,"results_complete":true}"#;

    const RED: &str = r#"{"event":"command_finished","exit_code":1,"results_complete":true}"#;

    fn only(command: &str, lines: &[&str], exit: i32) -> String {
        format!(
            "if [ \"$1\" = {command} ]; then\ncat <<'EOF'\n{}\nEOF\nexit {exit}\nfi\n",
            lines.join("\n")
        )
    }

    fn unresolved(path: &str, directive: &str) -> String {
        json!({
            "event": "error",
            "code": "generation_failed",
            "kind": "unresolved_import",
            "message": format!("unresolved import; add \"{directive}\""),
            "fix": {"path": path, "directive": directive},
        })
        .to_string()
    }

    fn unplaced(path: &str, directive: &str) -> String {
        json!({
            "event": "notice",
            "code": "dep_notice",
            "message": format!("unresolved import; add \"{directive}\""),
            "fix": {"path": path, "directive": directive},
        })
        .to_string()
    }

    fn with_user_step(name: &str, dx: &str) -> Fixture {
        let mut fixture = fixture(name, dx);
        fixture.repo.user_steps = vec![UserStep {
            path: "BUILD.bazel".to_owned(),
            line: DIRECTIVE.to_owned(),
            reason: "fast is optional".to_owned(),
        }];
        fixture
    }

    #[test]
    fn expected_findings_in_the_own_files_pass() {
        let mut fixture = fixture("outside-known", &only("check", &[FINDING, LINT, RED], 1));
        fixture.repo.expect_findings = Some(expect("finds | an import"));
        let report = report_of(&fixture);
        assert_eq!(report["repos"][0]["passed"], json!(true), "{report}");
        assert_eq!(step_of(&report, "baseline"), step("baseline"));
        assert_eq!(step_of(&report, "check"), rerun_step("check"));
        let summary = dx_testing::read(&fixture.runner.out.join("report.md"));
        assert!(summary.contains("ruff: finds \\| an import"), "{summary}");
        assert_eq!(
            columns(&summary, "| [greeter]"),
            columns(&summary, "| Repo "),
            "{summary}"
        );
    }

    #[test]
    fn expected_findings_excuse_nothing_else() {
        let error = r#"{"event":"error","code":"bazel_failed","message":"no route"}"#;
        let broken = r#"{"event":"build_failure","target":"//:lib","category":"action_failed"}"#;
        let truncated = r#"{"event":"notice","code":"findings_truncated","message":"9 left out"}"#;
        let refused =
            r#"{"event":"change","effect":"refused","reason":"stale_source","path":"greeter.py"}"#;
        let partial_phase = r#"{"event":"phase_finished","exit_code":1,"results_complete":false}"#;
        let silent_phase = r#"{"event":"phase_finished","exit_code":1}"#;
        let partial = r#"{"event":"command_finished","exit_code":1,"results_complete":false}"#;
        let silent = r#"{"event":"command_finished","exit_code":1}"#;
        let crash = r#"{"event":"command_finished","exit_code":101,"results_complete":true}"#;
        let written = r#"{"event":"diagnostic","severity":"warning","tool":"ruff","message":"bad","path":"MODULE.bazel"}"#;
        let changed = r#"{"event":"diagnostic","severity":"warning","tool":"ruff","message":"bad","path":"setup.cfg"}"#;
        let homeless =
            r#"{"event":"diagnostic","severity":"error","tool":"bazel","message":"restarted"}"#;
        let unnamed = FINDING.replace("ruff", "mypy");
        let note = r#"{"event":"diagnostic","severity":"info","tool":"ruff","message":"note","path":"greeter.py"}"#;
        let wiring =
            r#"{"event":"notice","code":"wiring_failed","message":"cannot edit MODULE.bazel"}"#;
        let phase = |name: &str| {
            json!({
                "event": "phase_finished",
                "phase": name,
                "correlation": format!("check/{name}"),
                "exit_code": 1,
                "results_complete": true,
            })
            .to_string()
        };
        let (generate, rerun, typecheck) = (
            phase("generate"),
            phase("rerun/generate"),
            phase("typecheck"),
        );
        let generated = r#"{"event":"diagnostic","severity":"warning","tool":"ruff","message":"bad","path":"greeter.py","correlation":"check/generate"}"#;
        for (lines, exit, want) in [
            (vec![wiring, FINDING, LINT, RED], 1, "cannot edit MODULE"),
            (vec![generated, &generate, RED], 1, "phase generate fails"),
            (
                vec![FINDING, LINT, &rerun, RED],
                1,
                "phase rerun/generate fails",
            ),
            (
                vec![FINDING, LINT, &typecheck, RED],
                1,
                "phase typecheck fails",
            ),
            (vec![FINDING, RED], 1, "none of its phases"),
            (vec![FINDING, error, RED], 1, "bazel_failed: no route"),
            (vec![FINDING, broken, RED], 1, "//:lib: action_failed"),
            (vec![FINDING, truncated, RED], 1, "9 left out"),
            (vec![FINDING, refused, RED], 1, "stale_source"),
            (vec![FINDING, partial_phase, RED], 1, "incomplete"),
            (vec![FINDING, silent_phase, RED], 1, "complete"),
            (vec![FINDING, partial], 1, "incomplete"),
            (vec![FINDING, silent], 1, "complete"),
            (vec![FINDING], 1, "before command_finished"),
            (vec![FINDING, RED, FINDING], 1, "before command_finished"),
            (vec![FINDING, RED, "{\"event\":"], 1, "unreadable"),
            (vec![FINDING, RED], 2, "does not match"),
            (vec![FINDING, crash], 101, "101"),
            (vec![FINDING, written, RED], 1, "(MODULE.bazel)"),
            (vec![FINDING, changed, RED], 1, "(setup.cfg)"),
            (vec![FINDING, homeless, RED], 1, "(no file)"),
            (
                vec![FINDING, &unnamed, LINT, RED],
                1,
                "does not name the tool of a finding (greeter.py): mypy",
            ),
            (vec![note, LINT, RED], 1, "phase lint fails"),
            (vec![FINISHED], 0, "remove expect_findings"),
        ] {
            let mut fixture = fixture(
                "outside-excuse",
                &format!(
                    "[ \"$1\" != generate ] || echo '[flake8]' > setup.cfg\n{}",
                    only("check", &lines, exit)
                        .replace("= check ]", "= check ] && [ \"$2\" = --apply ]")
                ),
            );
            fixture.repo.expect_findings = Some(expect("finds an import"));
            assert_fails(&report_of(&fixture), "check", want);
        }
    }

    #[test]
    fn a_finding_in_a_file_that_check_rewrote_must_be_older_than_the_rewrite() {
        let reported = [FINDING, LINT, RED].join("\n");
        for (baseline, want) in [
            (
                FINISHED.to_owned(),
                Some("(greeter.py): ruff: unused import"),
            ),
            (
                reported.replace("ruff", "mypy"),
                Some("(greeter.py): ruff: unused import"),
            ),
            (
                reported.replace("warning", "error"),
                Some("(greeter.py): ruff: unused import"),
            ),
            (reported.replace("unused import", "long line"), None),
            (reported.clone(), None),
        ] {
            let red = i32::from(baseline != FINISHED);
            let mut fixture = fixture(
                "outside-rewrite",
                &format!(
                    "if [ \"$1$2\" = check--apply ]; then echo 'print(1)' > greeter.py; fi\nif [ \"$1\" = check ] && [ \"$2\" != --apply ]; then\ncat <<'EOF'\n{baseline}\nEOF\nexit {red}\nfi\n{}",
                    only("check", &[&reported], 1)
                ),
            );
            fixture.repo.expect_findings = Some(expect("finds an import"));
            let report = report_of(&fixture);
            match want {
                Some(want) => assert_fails(&report, "check", want),
                None => assert_eq!(report["repos"][0]["passed"], json!(true), "{report}"),
            }
        }
    }

    #[test]
    fn a_rewrite_may_unmask_only_the_named_finding() {
        let reported = [FINDING, LINT, RED].join("\n");
        let entry = |path: &str, tool: &str| UnmaskedFinding {
            path: path.to_owned(),
            tool: tool.to_owned(),
            reason: "the formatter moves it off its ignore comment".to_owned(),
        };
        for (rewrite, unmasked, want) in [
            (true, entry("greeter.py", "ruff"), None),
            (
                true,
                entry("greeter.py", "mypy"),
                Some("(greeter.py): ruff: unused import"),
            ),
            (
                true,
                entry("other.py", "ruff"),
                Some("(greeter.py): ruff: unused import"),
            ),
            (
                false,
                entry("greeter.py", "ruff"),
                Some("remove it from unmasked_findings (greeter.py ruff)"),
            ),
        ] {
            let write = if rewrite {
                "echo 'print(1)' > greeter.py"
            } else {
                ":"
            };
            let mut fixture = fixture(
                "outside-unmasked",
                &format!(
                    "if [ \"$1$2\" = check--apply ]; then {write}; fi\nif [ \"$1\" = check ] && [ \"$2\" != --apply ]; then\necho '{FINISHED}'\nexit 0\nfi\n{}",
                    only("check", &[&reported], 1)
                ),
            );
            fixture.repo.expect_findings = Some(expect("finds an import"));
            fixture.repo.unmasked_findings = vec![unmasked];
            let report = report_of(&fixture);
            match want {
                Some(want) => assert_fails(&report, "check", want),
                None => assert_eq!(report["repos"][0]["passed"], json!(true), "{report}"),
            }
        }
    }

    #[test]
    fn a_broken_baseline_fails() {
        let error = r#"{"event":"error","code":"bazel_failed","message":"no route"}"#;
        for (lines, exit, want) in [
            (vec![error, RED], 1, "no route"),
            (
                vec![r#"{"event":"command_finished","exit_code":1}"#],
                1,
                "complete",
            ),
            (
                vec![r#"{"event":"command_finished","exit_code":9,"results_complete":true}"#],
                9,
                "9",
            ),
        ] {
            let mut fixture = fixture("outside-baseline", &only("check", &lines, exit));
            fixture.repo.expect_findings = Some(expect("finds an import"));
            assert_fails(&report_of(&fixture), "baseline", want);
        }
    }

    #[test]
    fn a_baseline_leaves_named_test_failures_to_the_test_step() {
        let red = r#"{"event":"error","code":"tests_failed","message":"1 test failed"}"#;
        let finished = r#"{"event":"command_finished","exit_code":3,"results_complete":true}"#;
        let named = FailedTest {
            target: "//:cli_test".to_owned(),
            case: "TestBuild".to_owned(),
            reason: "runs go build".to_owned(),
        };
        for (expected, want) in [(vec![named], "check"), (Vec::new(), "baseline")] {
            let mut fixture = fixture(
                "outside-baseline-tests",
                &only("check", &[red, finished], 3),
            );
            fixture.repo.expect_findings = Some(expect("finds an import"));
            fixture.repo.expect_failed_tests = expected;
            assert_eq!(report_of(&fixture)["repos"][0]["first_failing_step"], want);
        }
    }

    #[test]
    fn only_the_named_test_cases_may_fail() {
        let outcome = |cases: &[&str], failed: usize| {
            let failing: Vec<Value> = cases.iter().map(|case| json!({"name": case})).collect();
            json!({"event": "test_outcome", "status": "failed", "target": "//:cli_test", "cases_failed": failed, "failing_cases": failing})
                .to_string()
        };
        let red = r#"{"event":"error","code":"tests_failed","message":"1 test failed"}"#;
        let crash = r#"{"event":"error","code":"bazel_failed","message":"no route"}"#;
        let finished = r#"{"event":"command_finished","exit_code":3,"results_complete":true}"#;
        let one = outcome(&["TestBuild"], 1);
        let two = outcome(&["TestBuild", "TestRun"], 2);
        let cut = outcome(&["TestBuild"], 2);
        let silent = outcome(&[], 0);
        let crashed = one.replace("cases_failed", "cases_error");
        let retried = r#"{"event":"test_outcome","status":"passed_after_retry","target":"//:a"}"#;
        let empty = r#"{"event":"test_outcome","status":"no_cases","target":"//:b"}"#;
        for (lines, exit, want) in [
            (vec![one.as_str(), retried, empty, red, finished], 3, None),
            (vec![&crashed, red, finished], 3, None),
            (
                vec![&two, red, finished],
                3,
                Some("does not name //:cli_test TestRun"),
            ),
            (
                vec![&cut, red, finished],
                3,
                Some("does not name every case"),
            ),
            (
                vec![&silent, red, finished],
                3,
                Some("does not name every case"),
            ),
            (vec![&one, crash, finished], 3, Some("no route")),
            (vec![&one, red], 3, Some("before command_finished")),
            (vec![FINISHED], 0, Some("TestBuild does not fail")),
        ] {
            let mut fixture = fixture("outside-failed-test", &only("test", &lines, exit));
            fixture.repo.expect_failed_tests = vec![FailedTest {
                target: "//:cli_test".to_owned(),
                case: "TestBuild".to_owned(),
                reason: "runs go build".to_owned(),
            }];
            let report = report_of(&fixture);
            if let Some(want) = want {
                assert_fails(&report, "test", want);
                continue;
            }
            assert_eq!(report["repos"][0]["passed"], json!(true), "{report}");
            let summary = dx_testing::read(&fixture.runner.out.join("report.md"));
            assert!(
                summary.contains("//:cli_test TestBuild: runs go build"),
                "{summary}"
            );
        }
    }

    #[test]
    fn only_the_named_targets_may_fail_to_build() {
        let failure = |target: &str, category: &str| {
            json!({"event": "build_failure", "target": target, "category": category}).to_string()
        };
        let named = failure("//:cli", "action_failed");
        let consequence = failure("//:cli_alias", "target_not_built");
        let other = failure("//:lib", "action_failed");
        let red = r#"{"event":"error","code":"bazel_failed","message":"Bazel build failed"}"#;
        let refused = r#"{"event":"error","code":"wiring_failed","message":"not wired"}"#;
        let finished = r#"{"event":"command_finished","exit_code":1}"#;
        for (lines, exit, want) in [
            (vec![named.as_str(), &consequence, red, finished], 1, None),
            (
                vec![&named, &other, red, finished],
                1,
                Some("does not name a failure: build_failure: //:lib"),
            ),
            (vec![&named, refused, finished], 1, Some("not wired")),
            (vec![&named, red], 1, Some("before command_finished")),
            (
                vec![&consequence, red, finished],
                1,
                Some("//:cli does not fail"),
            ),
            (vec![FINISHED], 0, Some("//:cli does not fail")),
        ] {
            let mut fixture = fixture("outside-failed-build", &only("build", &lines, exit));
            fixture.repo.expect_failed_builds = vec![FailedBuild {
                target: "//:cli".to_owned(),
                reason: "imports a file the project does not have".to_owned(),
            }];
            let report = report_of(&fixture);
            if let Some(want) = want {
                assert_fails(&report, "build", want);
                continue;
            }
            assert_eq!(report["repos"][0]["passed"], json!(true), "{report}");
            let summary = dx_testing::read(&fixture.runner.out.join("report.md"));
            assert!(
                summary.contains("//:cli: imports a file the project does not have"),
                "{summary}"
            );
        }
    }

    #[test]
    fn a_test_step_passes_over_the_named_targets_only() {
        let failure = |target: &str, category: &str| {
            json!({"event": "build_failure", "target": target, "category": category}).to_string()
        };
        let unbuilt = |target: &str| {
            json!({"event": "test_outcome", "status": "failed_to_build", "target": target})
                .to_string()
        };
        let named = failure("//:cli", "action_failed");
        let consequence = failure("//:cli_test", "target_not_built");
        let other = failure("//:lib", "action_failed");
        let skipped = unbuilt("//:cli_test");
        let unexplained = unbuilt("//:lib_test");
        let red = r#"{"event":"error","code":"bazel_failed","message":"Bazel test failed"}"#;
        let finished = r#"{"event":"command_finished","exit_code":1,"results_complete":false}"#;
        for (lines, want) in [
            (
                vec![named.as_str(), &consequence, &skipped, red, finished],
                None,
            ),
            (
                vec![&named, &other, red, finished],
                Some("does not name a failure: build_failure: //:lib"),
            ),
            (
                vec![&named, &unexplained, red, finished],
                Some("//:lib_test does not name every case"),
            ),
            (vec![red, finished], Some("Bazel test failed")),
        ] {
            let mut fixture = fixture("outside-test-past", &only("test", &lines, 1));
            fixture.repo.expect_failed_builds = vec![FailedBuild {
                target: "//:cli".to_owned(),
                reason: "imports a file the project does not have".to_owned(),
            }];
            let report = report_of(&fixture);
            match want {
                Some(want) => assert_fails(&report, "test", want),
                None => assert_eq!(step_of(&report, "test"), rerun_step("test"), "{report}"),
            }
        }
    }

    #[test]
    fn a_check_passes_over_the_named_targets_only() {
        let failure = |target: &str| {
            json!({"event": "build_failure", "target": target, "category": "action_failed"})
                .to_string()
        };
        let named = failure("//:cli");
        let other = failure("//:lib");
        let red = r#"{"event":"error","code":"bazel_failed","message":"Bazel build failed"}"#;
        let lint = LINT.replace("\"results_complete\":true", "\"results_complete\":false");
        let finished = RED.replace("\"results_complete\":true", "\"results_complete\":false");
        for (lines, want) in [
            (vec![FINDING, &named, red, &lint, &finished], None),
            (
                vec![FINDING, &named, &other, red, &lint, &finished],
                Some("does not name a failure: build_failure: //:lib"),
            ),
            (vec![FINDING, &lint, &finished], Some("incomplete")),
        ] {
            let mut fixture = fixture("outside-check-past", &only("check", &lines, 1));
            fixture.repo.expect_findings = Some(expect("finds an import"));
            fixture.repo.expect_failed_builds = vec![FailedBuild {
                target: "//:cli".to_owned(),
                reason: "imports a file the project does not have".to_owned(),
            }];
            let report = report_of(&fixture);
            if let Some(want) = want {
                assert_fails(&report, "check", want);
                continue;
            }
            assert_eq!(step_of(&report, "check"), rerun_step("check"), "{report}");
        }
    }

    #[test]
    fn a_baseline_and_a_fix_pass_over_the_named_targets() {
        let named =
            json!({"event": "build_failure", "target": "//:cli", "category": "action_failed"})
                .to_string();
        let red = r#"{"event":"error","code":"bazel_failed","message":"Bazel build failed"}"#;
        let finished = RED.replace("\"results_complete\":true", "\"results_complete\":false");
        let refused = json!({"event": "change", "path": "a.md", "effect": "refused", "reason": "incomplete_collection"})
            .to_string();
        let held =
            json!({"event": "change", "path": "a.md", "effect": "refused", "reason": "conflict"})
                .to_string();
        let lint = LINT.replace("\"results_complete\":true", "\"results_complete\":false");
        for (change, want) in [(&refused, None), (&held, Some("did not write a fix"))] {
            let lines = [FINDING, &named, change, red, &lint, &finished];
            let mut fixture = fixture("outside-fix-past", &only("check", &lines, 1));
            fixture.repo.expect_findings = Some(expect("finds an import"));
            fixture.repo.expect_failed_builds = vec![FailedBuild {
                target: "//:cli".to_owned(),
                reason: "imports a file the project does not have".to_owned(),
            }];
            let report = report_of(&fixture);
            match want {
                Some(want) => assert_fails(&report, "check", want),
                None => assert_eq!(step_of(&report, "check"), rerun_step("check"), "{report}"),
            }
        }
    }

    #[test]
    fn a_build_without_a_target_fails() {
        let skipped = |labels: &[&str]| {
            json!({"event": "notice", "code": "targets_skipped", "message": "skipped", "skipped": [{"labels": labels}]})
                .to_string()
        };
        for (targets, notice, want) in [
            ("exit 0", None, Some("no target to build")),
            (
                "echo //:a; echo //:b; exit 0",
                Some(skipped(&["//:a", "//:b"])),
                Some("no target to build"),
            ),
            (
                "echo 'no such package' >&2; exit 7",
                None,
                Some("cannot list the targets"),
            ),
            (
                "echo //:a; echo //:b; exit 0",
                Some(skipped(&["//:a"])),
                None,
            ),
        ] {
            let lines: Vec<&str> = notice.as_deref().into_iter().chain([FINISHED]).collect();
            let fixture = fixture("outside-empty", &only("build", &lines, 0));
            shell_script(
                &fixture.runner.dx.with_file_name("bazel"),
                &format!("if [ \"$1\" = query ]; then {targets}; fi\n{BAZEL}"),
            );
            let report = report_of(&fixture);
            match want {
                Some(want) => assert_fails(&report, "build", want),
                None => assert_eq!(report["repos"][0]["passed"], json!(true), "{report}"),
            }
        }
    }

    #[test]
    fn a_repository_has_one_time_limit_for_all_steps() {
        let mut fixture = fixture(
            "outside-budget",
            "[ \"$1\" != generate ] || { : > \"${0%/*}/hung\"; exec sleep 600; }\n",
        );
        fixture.runner.wait = until_hung;
        fixture.runner.repo_timeout = Duration::from_secs(5);
        assert_fails(
            &report_of(&fixture),
            "generate",
            "used up the 5s that the repository has",
        );
    }

    #[test]
    fn the_report_holds_the_steps_so_far() {
        let fixture = fixture(
            "outside-partial",
            "for name in json md; do cp \"${0%/*}/../out/report.$name\" \"${0%/*}/../$1.$name\"; done\n",
        );
        let _report = report_of(&fixture);
        let work = fixture.runner.out.with_file_name("");
        for (during, last, count) in [
            ("init", "clone", 1),
            ("check", "check", 4),
            ("test", "test", 6),
        ] {
            let partial = read_json(&work.join(format!("{during}.json"))).expect(during);
            let repo = &partial["repos"][0];
            let steps = repo["steps"].as_array().expect("steps");
            assert_eq!(steps.len(), count, "{during}: {partial}");
            assert_eq!(steps[count - 1]["step"], json!(last));
            assert_eq!([&repo["finished"], &repo["passed"]], [false, false]);
            let summary = dx_testing::read(&work.join(format!("{during}.md")));
            assert!(
                summary.contains(&format!("stopped after `{last}`")),
                "{summary}"
            );
        }
    }

    #[test]
    fn exit_code_zero_does_not_hide_a_broken_run() {
        let error = r#"{"event":"error","code":"bazel_failed","message":"no route"}"#;
        let broken = r#"{"event":"build_failure","target":"//:lib","message":"no such package"}"#;
        let partial = r#"{"event":"command_finished","exit_code":0,"results_complete":false}"#;
        let silent = r#"{"event":"command_finished","exit_code":0}"#;
        let refused =
            r#"{"event":"change","effect":"refused","reason":"stale_source","path":"greeter.py"}"#;
        let written = r#"{"event":"diagnostic","severity":"info","tool":"ruff","message":"note","path":"MODULE.bazel"}"#;
        for (command, lines, want) in [
            ("generate", vec![error, FINISHED], "no route"),
            ("build", vec![broken, FINISHED], "//:lib: no such package"),
            ("build", vec![], "before command_finished"),
            ("test", vec![partial], "incomplete"),
            ("check", vec![silent], "complete"),
            ("check", vec![refused, FINISHED], "stale_source"),
            ("check", vec![written, FINISHED], "(MODULE.bazel)"),
        ] {
            let fixture = fixture("outside-green", &only(command, &lines, 0));
            assert_fails(&report_of(&fixture), command, want);
        }
    }

    #[test]
    fn a_failed_build_names_the_target() {
        let broken = r#"{"event":"build_failure","target":"//:lib","message":"no such package"}"#;
        let error = r#"{"event":"error","code":"bazel_failed","message":"see stderr"}"#;
        let fixture = fixture("outside-build", &only("build", &[broken, error, RED], 1));
        let report = report_of(&fixture);
        assert_fails(&report, "build", "build_failure: //:lib: no such package");
        assert_eq!(step_of(&report, "test"), rerun_step("test"));
    }

    #[test]
    fn a_user_step_that_dx_asks_for_is_added() {
        let failed = only("generate", &[&unresolved("BUILD.bazel", DIRECTIVE), RED], 1);
        let listed = only(
            "generate",
            &[&unplaced("BUILD.bazel", DIRECTIVE), FINISHED],
            0,
        );
        let existing_build = "echo 'exports_files([\"greeter.py\"])' > BUILD.bazel\n";
        for (asks, existing) in [
            (&failed, ""),
            (&failed, existing_build),
            (&listed, existing_build),
        ] {
            let fixture = with_user_step(
                "outside-step",
                &format!(
                    "if [ \"$1\" = init ]; then :\n{existing}fi\nif ! grep -qxF '{DIRECTIVE}' BUILD.bazel 2>/dev/null; then\n{asks}fi\n[ \"$1\" != test ] || cat BUILD.bazel >&2\n"
                ),
            );
            let report = report_of(&fixture);
            assert_eq!(report["repos"][0]["passed"], json!(true), "{report}");
            assert_eq!(step_of(&report, "user_steps"), step("user_steps"));
            assert_eq!(step_of(&report, "generate"), step("generate"));
            let build = dx_testing::read(&fixture.runner.out.join("logs/greeter/test.stderr"));
            assert_eq!(build.contains("exports_files"), !existing.is_empty());
        }
    }

    #[test]
    fn a_user_step_that_dx_does_not_ask_for_fails() {
        for (lines, exit) in [
            (vec![FINISHED.to_owned()], 0),
            (
                vec![unresolved("app/BUILD.bazel", DIRECTIVE), RED.to_owned()],
                1,
            ),
            (
                vec![
                    unresolved("BUILD.bazel", &format!("{DIRECTIVE}er")),
                    RED.to_owned(),
                ],
                1,
            ),
        ] {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            let fixture = with_user_step("outside-stale-step", &only("generate", &lines, exit));
            let report = report_of(&fixture);
            assert_fails(&report, "user_steps", "dx does not ask for the user step");
        }
    }

    fn with_user_move(name: &str, dx: &str) -> Fixture {
        let mut fixture = fixture(name, dx);
        fixture.repo.user_moves = vec![UserMove {
            from: "setup.cfg".to_owned(),
            to: "welcome.cfg".to_owned(),
            reason: "dx names its tests".to_owned(),
        }];
        fixture
    }

    #[test]
    fn a_user_move_that_dx_asks_for_is_run() {
        let asks = json!({
            "event": "error",
            "code": "generation_failed",
            "message": "setup.cfg holds tests: git mv setup.cfg welcome.cfg",
        })
        .to_string();
        let fixture = with_user_move(
            "outside-move",
            &format!(
                "if [ -f setup.cfg ]; then\n{}fi\n[ \"$1\" != test ] || ls >&2\n",
                only("generate", &[&asks, RED], 1)
            ),
        );
        let report = report_of(&fixture);
        assert_eq!(report["repos"][0]["passed"], json!(true), "{report}");
        let files = dx_testing::read(&fixture.runner.out.join("logs/greeter/test.stderr"));
        assert!(files.lines().any(|file| file == "welcome.cfg"), "{files}");
    }

    #[test]
    fn a_user_move_that_dx_does_not_ask_for_fails() {
        let fixture = with_user_move("outside-stale-move", &only("generate", &[FINISHED], 0));
        let report = report_of(&fixture);
        assert_fails(&report, "user_steps", "dx does not ask for the user step");
    }

    fn until_dumped(server_dirs: &[PathBuf]) {
        for dir in server_dirs {
            dx_test_wait::path_appears(&dir.join("jvm.out"), dx_test_wait::time_left())
                .expect("the server dumps");
        }
    }

    #[test]
    fn a_step_that_times_out_keeps_the_dump_of_its_bazel_server() {
        let mut fixture = fixture(
            "outside-hang",
            "if [ \"$1\" = generate ]; then\nbase=$HOME/.cache/bazel/user/base\nmkdir -p \"$base/server\"\necho $$ > \"$base/server/server.pid.txt\"\ntrap 'echo threads > \"$base/jvm.tmp\" && mv \"$base/jvm.tmp\" \"$base/server/jvm.out\"' QUIT\n: > \"${0%/*}/hung\"\nwhile :; do sleep 600 & wait $!; done\nfi\n",
        );
        fixture.runner.wait = until_hung;
        fixture.runner.settle = until_dumped;
        fixture.runner.step_timeout = Duration::from_secs(5);
        let report = report_of(&fixture);
        assert_fails(&report, "generate", "timed out");
        let logs = fixture.runner.out.join("logs/greeter");
        let kept = std::fs::read_dir(&logs)
            .expect("logs")
            .map(|entry| entry.expect("log").path())
            .find(|path| path.to_string_lossy().ends_with(".jvm.out"))
            .expect("a kept dump");
        assert_eq!(dx_testing::read(&kept), "threads\n");
    }

    const APP: &str = r#"load("@rules_dx//cc:defs.bzl", "cc_library")
load("@rules_dx//erlang:defs.bzl", "erlang_app")
load("//app:own.bzl", "own_rule")

cc_library(
    name = "greeter",
)

erlang_app(
    name = "other",
)

own_rule(
    name = "own",
)
"#;

    fn app(build: &str) -> String {
        format!(
            "mkdir -p app\n[ -f app/BUILD.bazel ] || cat > app/BUILD.bazel << 'EOF'\n{build}EOF\n"
        )
    }

    fn file(name: &str, text: &str) -> String {
        format!("cat > app/{name} << 'EOF'\n{text}EOF\n")
    }

    #[test]
    fn a_target_gets_the_setting_of_its_language() {
        let asks = r#"{"event":"error","code":"warnings_as_errors","message":"bazel failed"}"#;
        let calls = |load: &str, attributes: &str, more: &str| {
            format!("{load}\nRULE(\n    name = \"x\",\n{attributes})\n{more}")
        };
        let options = r#"
kotlinc_options(
    name = "x_warnings",
    base = "@rules_dx//kotlin:kotlinc_opts",
    warn = "report",
)
"#;
        for (lang, rule, target, mnemonic, own, want, more) in [
            (
                "haskell",
                "haskell_library",
                "x_upstream",
                "HaskellBuildLibrary",
                "    ghcopts = [\"-O2\"],\n",
                "    ghcopts = [\"-O2\"] + [\"-Wwarn\"],\n",
                "",
            ),
            (
                "java",
                "java_library",
                "x_upstream",
                "Javac",
                "",
                "    javacopts = [\"-Werror:none\", \"-XepAllErrorsAsWarnings\"],\n",
                "",
            ),
            (
                "csharp",
                "csharp_library",
                "x_upstream",
                "CSharpCompile",
                "",
                "    treat_warnings_as_errors = False,\n",
                "",
            ),
            (
                "kotlin",
                "kotlin_library",
                "x_upstream",
                "KotlinCompile",
                "",
                "    kotlinc_opts = \":x_warnings\",\n",
                options,
            ),
            (
                "scala",
                "scala_library",
                "x_upstream",
                "Javac",
                "",
                "    javacopts = [\"-Werror:none\", \"-XepAllErrorsAsWarnings\"],\n",
                "",
            ),
            (
                "cuda",
                "cuda_library",
                "x_upstream",
                "CudaCompile",
                "",
                "    copts = [\"-w\"],\n",
                "",
            ),
            (
                "cuda",
                "cuda_binary",
                "x_cuda_upstream",
                "CudaCompile",
                "",
                "    cuda_copts = [\"-w\"],\n",
                "",
            ),
            (
                "cuda",
                "cuda_binary",
                "x_upstream",
                "CppCompile",
                "",
                "    copts = [\"-Wno-error\"],\n",
                "",
            ),
            (
                "cuda",
                "cuda_test",
                "x_cuda_upstream",
                "CudaCompile",
                "",
                "    cuda_copts = [\"-w\"],\n",
                "",
            ),
            (
                "cuda",
                "cuda_bench",
                "x_bin_cuda_upstream",
                "CudaCompile",
                "",
                "    cuda_copts = [\"-w\"],\n",
                "",
            ),
            (
                "java",
                "java_bench",
                "x_bin_upstream",
                "Javac",
                "",
                "    javacopts = [\"-Werror:none\", \"-XepAllErrorsAsWarnings\"],\n",
                "",
            ),
        ] {
            let failure = json!({
                "event": "build_failure",
                "target": format!("//app:{target}"),
                "action": {"mnemonic": mnemonic},
                "message": "compile failed",
            })
            .to_string();
            let load = format!("load(\"@rules_dx//{lang}:defs.bzl\", \"{rule}\")\n");
            let options_load = if more.is_empty() {
                String::new()
            } else {
                format!("load(\"@rules_dx//{lang}:defs.bzl\", \"kotlinc_options\")\n")
            };
            let before = calls(&load, own, "").replace("RULE", rule);
            let after = calls(&format!("{options_load}{load}"), want, more).replace("RULE", rule);
            let mut fixture = fixture(
                "outside-allowed",
                &format!(
                    "{}{}if ! diff app/want app/BUILD.bazel >&2; then\n{}fi\n",
                    app(&before),
                    file("want", &after),
                    only("build", &[&failure, asks, RED], 1)
                ),
            );
            fixture.repo.allow_warnings = Some("x has warnings".to_owned());
            let report = report_of(&fixture);
            assert_eq!(
                report["repos"][0]["passed"],
                json!(true),
                "{rule} {mnemonic}: {report}"
            );
        }
    }

    #[test]
    fn a_target_that_fails_on_a_warning_is_allowed_to_warn() {
        let asks = r#"{"event":"error","code":"warnings_as_errors","message":"bazel failed"}"#;
        let other = r#"{"event":"error","code":"bazel_failed","message":"no route"}"#;
        let failure = |target: &str| {
            json!({"event": "build_failure", "target": target, "message": "compile failed"})
                .to_string()
        };
        let greeter = failure("//app:greeter_upstream");
        let second = failure("//app:other_upstream_beam_files");
        let of_test_app = failure("//app:greeter_test_app_upstream_beam_files");
        let test_app = failure("//app:greeter_test_app");
        let deploy_jar = failure("//app:greeter_deploy.jar");
        let unknown = failure("//app:absent_upstream");
        let own = failure("//app:own");
        let consequence = json!({"event": "build_failure", "target": "//app:absent", "category": "target_not_built"})
            .to_string();
        let missing = |setting: &str| format!("! grep -q '{setting}' app/BUILD.bazel");
        let first = r#"copts = \["-Wno-error"\]"#;
        let fails = |lines: &[&str]| only("build", lines, 1);
        let both = format!(
            "if {}; then\n{}elif {}; then\n{}fi\n",
            missing(first),
            fails(&[&greeter, &consequence, asks, RED]),
            missing("warnings_as_errors = False"),
            fails(&[&second, asks, RED]),
        );
        for (body, want) in [
            (both, None),
            (
                format!(
                    "if {}; then\n{}fi\n",
                    missing(first),
                    fails(&[&of_test_app, &test_app, &deploy_jar, asks, RED])
                ),
                None,
            ),
            (String::new(), Some("dx does not ask to allow warnings")),
            (
                fails(&[&greeter, other, RED]),
                Some("dx does not ask to allow warnings"),
            ),
            (fails(&[&greeter, asks, RED]), Some("dx still asks")),
            (
                fails(&[&unknown, asks, RED]),
                Some("no BUILD file declares //app:absent"),
            ),
            (
                fails(&[&own, asks, RED]),
                Some("dx knows no setting that allows the warnings of own_rule"),
            ),
        ] {
            let mut fixture = fixture("outside-warnings", &format!("{}{body}", app(APP)));
            fixture.repo.allow_warnings = Some("greeter has warnings".to_owned());
            let report = report_of(&fixture);
            if let Some(want) = want {
                assert_fails(&report, "allow_warnings", want);
            } else {
                assert_eq!(report["repos"][0]["passed"], json!(true), "{report}");
                assert_eq!(step_of(&report, "allow_warnings"), step("allow_warnings"));
                assert_eq!(step_of(&report, "build"), rerun_step("build"));
            }
        }
    }

    #[test]
    fn the_first_generate_may_only_fail_for_the_user_steps() {
        let asked = unresolved("BUILD.bazel", DIRECTIVE);
        let other = r#"{"event":"error","code":"bazel_failed","message":"no route"}"#;
        let wiring = r#"{"event":"notice","code":"wiring_failed","message":"cannot edit"}"#;
        for (lines, end, want) in [
            (vec![&*asked, other, RED], "exit 1", "no route"),
            (vec![&*asked, wiring, RED], "exit 1", "cannot edit"),
            (vec![&*asked], "exit 1", "before command_finished"),
            (
                vec![&*asked],
                ": > \"${0%/*}/hung\"; exec sleep 600",
                "timed out",
            ),
        ] {
            let mut fixture = with_user_step(
                "outside-first",
                &format!(
                    "if [ \"$1\" = generate ] && ! grep -qxF '{DIRECTIVE}' BUILD.bazel 2>/dev/null; then\ncat <<'EOF'\n{}\nEOF\n{end}\nfi\n",
                    lines.join("\n")
                ),
            );
            fixture.runner.wait = until_hung;
            fixture.runner.step_timeout = Duration::from_secs(5);
            let report = report_of(&fixture);
            assert_fails(&report, "user_steps", want);
            assert_eq!(step_of(&report, "generate"), step("generate"));
        }
    }

    #[test]
    fn a_failed_generate_reports_every_error_by_kind() {
        let first = unresolved("BUILD.bazel", DIRECTIVE);
        let second = unresolved("app/BUILD.bazel", "# gazelle:dx_ignore_import python slow");
        let other = r#"{"event":"error","code":"generation_failed","message":"no | manifest"}"#;
        let body = only("generate", &[&first, &second, other, RED], 1);
        for (fixture, name) in [
            (fixture("outside-kinds", &body), "generate"),
            (with_user_step("outside-kinds-step", &body), "user_steps"),
        ] {
            let report = report_of(&fixture);
            let errors = step_of(&report, name)["errors"].clone();
            let count = |kind: &str| errors[kind].as_array().map(Vec::len);
            assert_eq!(count("unresolved_import"), Some(2), "{errors}");
            assert_eq!(
                errors["generation_failed"],
                json!(["generation_failed: no | manifest"])
            );
            let summary = dx_testing::read(&fixture.runner.out.join("report.md"));
            for want in ["python fast", "python slow", "no | manifest"] {
                assert!(summary.contains(want), "{want}: {summary}");
            }
        }
    }

    fn expect(reason: &str) -> ExpectFindings {
        ExpectFindings {
            tools: ["ruff".to_owned()].into(),
            reason: reason.to_owned(),
        }
    }
}
