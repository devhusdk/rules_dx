#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_testing::{read_json, shell_script, write};
    use outside_repos::{
        ExpectFindings, FailedTest, Repo, Runner, UserStep, count_repos, parse_list, select,
    };
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;

    const LIST: &str = include_str!("../repos.json");
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    const BAZEL: &str = r#"if [ "$1" = query ]; then echo //:greeter; echo //:other; fi
[ "$1" = info ] || exit 0
mkdir -p "$HOME/base/external/rules_a" "$HOME/base/external/rules_b" "$HOME/cache/content_addressable/sha256/1"
: > "$HOME/base/external/@rules_a.marker"
printf 12345 > "$HOME/cache/content_addressable/sha256/1/file"
chmod 500 "$HOME/base/external/rules_a"
echo "output_base: $HOME/base"
echo "repository_cache: $HOME/cache"
"#;

    const FINISHED: &str = r#"{"event":"command_finished","exit_code":0,"results_complete":true}"#;
    const FINDING: &str = r#"{"event":"diagnostic","severity":"warning","tool":"ruff","message":"unused import","path":"greeter.py","correlation":"check/lint"}"#;
    const LINT: &str = r#"{"event":"phase_finished","phase":"lint","correlation":"check/lint","exit_code":1,"results_complete":true}"#;
    const RED: &str = r#"{"event":"command_finished","exit_code":1,"results_complete":true}"#;

    struct Fixture {
        _scratch: dx_test_scratch::TempDir,
        repo: Repo,
        runner: Runner,
    }

    fn fixture(name: &str, dx: &str) -> Fixture {
        let (scratch, work) = dx_testing::canonical_tempdir(name);
        let source = work.join("greeter");
        write(&source.join("greeter.py"), "print(\"hello\")\n");
        write(&source.join("setup.cfg"), "[metadata]\n");
        dx_test_git::init_main(&source, &work);
        dx_test_git::commit_all(&source, &work, "greeter");
        let commit = dx_test_git::git_ok(&source, &work, &["rev-parse", "HEAD"]);
        let tools = work.join("bin");
        let checkout = work.join("rules_dx-e\u{301}");
        let out = work.join("out");
        fs::create_dir_all(&out).expect("create the report directory");
        shell_script(&tools.join("bazel"), BAZEL);
        shell_script(
            &tools.join("dx"),
            &format!(
                r#"[ -z "${{CARGO_MANIFEST_DIR-}}${{TEST_TMPDIR-}}" ] || exit 90
[ -f greeter.py ] || exit 91
case "$*" in
  "init --apply --no-generate"*)
    echo 'module(name = "my_project")' > MODULE.bazel
    [ "$#" = 3 ] || {{ echo "dx: $*" >&2; exit 1; }}
    ;;
  *)
    if [ "$1" = init ]; then
      [ ! -f "$HOME/imported" ] || exit 93
      : > "$HOME/imported"
      set -- generate --apply
    fi
    [ -f "$HOME/imported" ] || exit 94
    case "$(cat MODULE.bazel)" in
      *'path = "{}"'*) ;;
      *) exit 92 ;;
    esac
    ;;
esac
{dx}
[ "$1" = init ] || echo '{FINISHED}'
"#,
                checkout.display()
            ),
        );
        Fixture {
            repo: Repo {
                url: source.display().to_string(),
                commit,
                languages: vec!["python".to_owned()],
                expect_failed_tests: Vec::new(),
                expect_findings: None,
                user_steps: Vec::new(),
                accept_licenses: Vec::new(),
                allow_warnings: None,
            },
            runner: Runner {
                dx: tools.join("dx"),
                rules_dx: checkout,
                out,
                path: dx_test_git::path_with_git([tools]),
                runner_environment: Some("github-hosted".into()),
                scratch: None,
                step_timeout: outside_repos::STEP_TIMEOUT,
                repo_timeout: outside_repos::REPO_TIMEOUT,
            },
            _scratch: scratch,
        }
    }

    fn expect(reason: &str) -> ExpectFindings {
        ExpectFindings {
            tools: ["ruff".to_owned()].into(),
            reason: reason.to_owned(),
        }
    }

    fn drop_times(report: &mut Value) {
        for repo in report["repos"].as_array_mut().expect("repos") {
            for step in repo["steps"].as_array_mut().expect("steps") {
                for key in ["cold_ms", "warm_ms"] {
                    if let Some(time) = step.get_mut(key) {
                        assert!(time.is_u64(), "{key}: {time}");
                        *time = json!(0);
                    }
                }
            }
        }
    }

    fn report_of(fixture: &Fixture) -> Value {
        let report = fixture
            .runner
            .run(core::slice::from_ref(&fixture.repo))
            .expect("the runner finishes");
        let mut json = read_json(&fixture.runner.out.join("report.json")).expect("report.json");
        assert_eq!(json["repos"][0]["passed"], json!(report.passed()));
        drop_times(&mut json);
        json
    }

    fn columns(summary: &str, row: &str) -> usize {
        summary
            .lines()
            .find(|line| line.starts_with(row))
            .map_or(0, |line| line.replace("\\|", "").matches('|').count())
    }

    fn step(name: &str) -> Value {
        json!({"step": name, "passed": true, "cold_ms": 0})
    }

    fn rerun_step(name: &str) -> Value {
        json!({"step": name, "passed": true, "cold_ms": 0, "warm_ms": 0})
    }

    fn failed_step(name: &str, failure: &str) -> Value {
        json!({"step": name, "passed": false, "cold_ms": 0, "failure": failure})
    }

    fn only(command: &str, lines: &[&str], exit: i32) -> String {
        format!(
            "if [ \"$1\" = {command} ]; then\ncat <<'EOF'\n{}\nEOF\nexit {exit}\nfi\n",
            lines.join("\n")
        )
    }

    fn step_of(report: &Value, name: &str) -> Value {
        report["repos"][0]["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .find(|step| step["step"] == json!(name))
            .cloned()
            .expect(name)
    }

    fn assert_fails(report: &Value, name: &str, want: &str) {
        let step = step_of(report, name);
        assert_eq!(step["passed"], json!(false), "{want}");
        let failure = step["failure"].as_str().expect("a failure");
        assert!(failure.contains(want), "{want}: {failure}");
        assert_eq!(report["repos"][0]["passed"], json!(false));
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
            "[ \"$1\" != generate ] || exec sleep 600\n",
        );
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

    const DIRECTIVE: &str = "# gazelle:dx_ignore_import python fast";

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
        let allowed = |count: u32| {
            format!("[ \"$(grep -c 'warnings_as_errors = False' app/BUILD.bazel)\" -lt {count} ]")
        };
        let fails = |lines: &[&str]| only("build", lines, 1);
        let both = format!(
            "if {}; then\n{}elif {}; then\n{}fi\n",
            allowed(1),
            fails(&[&greeter, asks, RED]),
            allowed(2),
            fails(&[&second, asks, RED]),
        );
        for (body, want) in [
            (both, None),
            (
                format!(
                    "if {}; then\n{}fi\n",
                    allowed(1),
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
        ] {
            let mut fixture = fixture(
                "outside-warnings",
                &format!(
                    "mkdir -p app\n[ -f app/BUILD.bazel ] || printf 'a(\\n    name = \"greeter\",\\n)\\n\\nb(\\n    name = \"other\",\\n)\\n' > app/BUILD.bazel\n{body}"
                ),
            );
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
            (vec![&*asked], "exec sleep 600", "timed out"),
        ] {
            let mut fixture = with_user_step(
                "outside-first",
                &format!(
                    "if [ \"$1\" = generate ] && ! grep -qxF '{DIRECTIVE}' BUILD.bazel 2>/dev/null; then\ncat <<'EOF'\n{}\nEOF\n{end}\nfi\n",
                    lines.join("\n")
                ),
            );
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

    #[test]
    fn the_report_has_every_field_of_a_passing_repo() {
        let fixture = fixture("outside-pass", "");
        assert_eq!(
            report_of(&fixture),
            json!({
                "schema": outside_repos::REPORT_SCHEMA,
                "repos": [{
                    "name": "greeter",
                    "url": fixture.repo.url,
                    "commit": fixture.repo.commit,
                    "languages": ["python"],
                    "finished": true,
                    "passed": true,
                    "steps": [
                        step("clone"),
                        step("init"),
                        step("generate"),
                        rerun_step("check"),
                        rerun_step("build"),
                        rerun_step("test"),
                    ],
                    "fetched": {"external_repos": 2, "downloaded_bytes": 5},
                }],
                "languages": {"python": {"passed": 1, "repos": 1}},
            })
        );
    }

    #[test]
    fn init_accepts_the_licenses_of_the_repository() {
        let mut fixture = fixture("outside-licenses", "");
        fixture.repo.accept_licenses = vec!["cuda-eula".to_owned()];
        let report = report_of(&fixture);
        assert_fails(&report, "init", "--accept-license=cuda-eula");
    }

    #[test]
    fn the_report_names_the_first_failing_step_and_why() {
        let finding = r#"{"event":"diagnostic","severity":"error","tool":"ruff","message":"unused | import"}"#;
        let error = r#"{"event":"error","code":"fetch_failed","message":"no route"}"#;
        let cases = [
            (
                "init",
                "printf '%s\\n' 'dx: disk_low: 1 GB left' 'dx: init_failed: no license' 'next: dx init --accept-license' >&2; exit 1".to_owned(),
                vec![
                    step("clone"),
                    failed_step("init", "dx: init_failed: no license"),
                ],
            ),
            (
                "generate",
                format!("echo '{finding}'; echo '{error}'; exit 1"),
                vec![
                    step("clone"),
                    step("init"),
                    {
                        let mut failed = failed_step("generate", "fetch_failed: no route");
                        failed["errors"] = json!({"fetch_failed": ["fetch_failed: no route"]});
                        failed
                    },
                ],
            ),
            (
                "check",
                format!("echo '{finding}'; exit 1"),
                vec![
                    step("clone"),
                    step("init"),
                    step("generate"),
                    failed_step("check", "ruff: unused | import"),
                    rerun_step("build"),
                    rerun_step("test"),
                ],
            ),
            (
                "test",
                "exit 4".to_owned(),
                vec![
                    step("clone"),
                    step("init"),
                    step("generate"),
                    rerun_step("check"),
                    rerun_step("build"),
                    failed_step("test", "exit code 4"),
                ],
            ),
        ];
        for (name, body, steps) in cases {
            let fixture = fixture(
                "outside-fail",
                &format!("[ \"$1\" != {name} ] || {{ {body}; }}\n"),
            );
            let report = report_of(&fixture);
            let repo = &report["repos"][0];
            assert_eq!(repo["passed"], json!(false), "{name}");
            assert_eq!(repo["first_failing_step"], json!(name));
            assert_eq!(repo["steps"], json!(steps), "{name}");
            let summary = dx_testing::read(&fixture.runner.out.join("report.md"));
            assert_eq!(
                columns(&summary, "| [greeter]"),
                columns(&summary, "| Repo "),
                "{summary}"
            );
            assert_eq!(
                report["languages"],
                json!({"python": {"passed": 0, "repos": 1}})
            );
        }
    }

    #[test]
    fn a_step_that_fails_only_when_warm_fails() {
        let fixture = fixture(
            "outside-warm",
            "if [ \"$1\" = check ]; then [ ! -f \"$HOME/ran\" ] || exit 5; : > \"$HOME/ran\"; fi\n",
        );
        let report = report_of(&fixture);
        assert_eq!(report["repos"][0]["first_failing_step"], json!("check"));
    }

    #[test]
    fn a_missing_commit_fails_the_clone_step() {
        let mut fixture = fixture("outside-clone", "");
        COMMIT.clone_into(&mut fixture.repo.commit);
        let report = report_of(&fixture);
        assert_eq!(report["repos"][0]["first_failing_step"], json!("clone"));
        assert_eq!(
            report["repos"][0]["steps"].as_array().map(Vec::len),
            Some(1)
        );
    }

    #[test]
    fn the_checked_in_list_is_valid() {
        let repos = parse_list(LIST).expect("repos.json is valid");
        let name = repos.first().expect("a repo").name().to_owned();
        let picked = select(repos.clone(), core::slice::from_ref(&name)).expect("a known name");
        assert_eq!(picked.iter().map(Repo::name).collect::<Vec<_>>(), [name]);
        let error = select(repos, &["no-such-repo".to_owned()]).expect_err("an unknown name");
        assert!(error.contains("no-such-repo"), "{error}");
    }

    #[test]
    fn a_list_entry_that_cannot_run_is_refused() {
        let entry = |commit: &str, languages: &[&str]| json!({"url": "https://example.com/a/one", "commit": commit, "languages": languages});
        for (list, want) in [
            (json!([entry("main", &["go"])]), "main"),
            (json!([entry(COMMIT, &[])]), "no language"),
            (json!([entry(COMMIT, &["klingon"])]), "klingon"),
            (
                json!([entry(COMMIT, &["go"]), entry(COMMIT, &["go"])]),
                "one",
            ),
        ] {
            let error = parse_list(&list.to_string()).expect_err(want);
            assert!(error.contains(want), "{error}");
        }
        let step = json!([{"path": "BUILD.bazel", "line": DIRECTIVE, "reason": " "}]);
        for (key, value) in [
            ("expect_findings", json!({"tools": ["ruff"], "reason": ""})),
            (
                "expect_failed_tests",
                json!([{"target": "//:cli_test", "case": "TestBuild", "reason": ""}]),
            ),
            ("user_steps", step),
            ("allow_warnings", json!("")),
        ] {
            let mut unexplained = entry(COMMIT, &["go"]);
            unexplained[key] = value;
            let error = parse_list(&json!([unexplained]).to_string()).expect_err(key);
            assert!(error.contains("no reason"), "{error}");
        }
    }

    #[test]
    fn nothing_runs_outside_a_disposable_machine() {
        for environment in [None, Some("self-hosted")] {
            let mut fixture = fixture("outside-guard", "");
            fixture.runner.runner_environment = environment.map(Into::into);
            let error = fixture
                .runner
                .run(core::slice::from_ref(&fixture.repo))
                .expect_err("the runner refuses");
            assert!(error.contains("refusing to run"), "{error}");
            let written = fs::read_dir(&fixture.runner.out).expect("the report directory");
            assert_eq!(written.count(), 0, "{environment:?}");
        }
    }

    #[test]
    fn a_late_failure_keeps_the_earlier_results() {
        let fixture = fixture(
            "outside-late",
            r#"[ "$1" != init ] || ! grep -q '"finished": true' "${0%/*}/../out/report.json" || rm MODULE.bazel
"#,
        );
        let error = fixture
            .runner
            .run(&[fixture.repo.clone(), fixture.repo.clone()])
            .expect_err("the second repo stops the runner");
        assert!(error.contains("MODULE.bazel"), "{error}");
        let report = read_json(&fixture.runner.out.join("report.json")).expect("report.json");
        assert_eq!(report["repos"].as_array().map(Vec::len), Some(2));
        for (index, want) in [true, false].into_iter().enumerate() {
            let repo = &report["repos"][index];
            assert_eq!([&repo["finished"], &repo["passed"]], [want, want]);
        }
        let summary = dx_testing::read(&fixture.runner.out.join("report.md"));
        assert!(summary.contains("| python | 1 of 2 |"), "{summary}");
    }

    #[test]
    fn a_failed_repository_keeps_the_bazel_worker_logs() {
        for (name, end, kept) in [
            ("outside-worker-red", r#"[ "$1" = init ] || exit 1"#, true),
            ("outside-worker-green", "", false),
        ] {
            let fixture = fixture(
                name,
                &format!(
                    r#"mkdir -p "$HOME/base/bazel-workers"
echo "worker died" > "$HOME/base/bazel-workers/multiplex-worker-1-Javac.log"
{end}
"#
                ),
            );
            drop(report_of(&fixture));
            let log = fixture
                .runner
                .out
                .join("logs/greeter/bazel-workers/multiplex-worker-1-Javac.log");
            assert_eq!(log.exists(), kept, "{name}");
        }
    }

    #[test]
    fn a_step_that_hits_the_time_limit_keeps_its_log() {
        let mut fixture = fixture(
            "outside-timeout",
            "[ \"$1\" != generate ] || { echo loading; echo fetching >&2; exec sleep 600; }\n",
        );
        fixture.runner.step_timeout = Duration::from_secs(5);
        let report = report_of(&fixture);
        let failed = failed_step("generate", "timed out after 5s");
        assert_eq!(report["repos"][0]["steps"][2], failed);
        let logs = fixture.runner.out.join("logs/greeter");
        assert_eq!(dx_testing::read(&logs.join("generate.stdout")), "loading\n");
        assert_eq!(
            dx_testing::read(&logs.join("generate.stderr")),
            "fetching\n"
        );
    }

    #[test]
    fn the_scratch_directory_is_below_out_and_removed() {
        let mut fixture = fixture("outside-clean", "pwd >&2\n");
        let other = fixture.runner.rules_dx.with_file_name("other");
        for scratch in [None, Some(other)] {
            let want = scratch
                .clone()
                .unwrap_or_else(|| fixture.runner.out.join("scratch"));
            fixture.runner.scratch = scratch;
            let _report = report_of(&fixture);
            let log = fixture.runner.out.join("logs/greeter/test.stderr");
            let repo = dx_testing::read(&log);
            assert!(Path::new(repo.trim()).starts_with(&want), "{repo}");
            assert!(!Path::new(repo.trim()).exists(), "{repo}");
        }
    }

    #[test]
    fn only_a_missing_external_directory_counts_as_no_repos() {
        let (_scratch, work) = dx_testing::canonical_tempdir("count_repos");
        let external = work.join("external");
        assert_eq!(count_repos(&external), Ok(0));
        write(&external, "not a directory");
        let error = count_repos(&external).unwrap_err();
        assert!(error.contains(&external.display().to_string()), "{error}");
    }
}
