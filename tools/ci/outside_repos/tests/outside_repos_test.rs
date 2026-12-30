mod fixture;

#[cfg(test)]
mod tests {
    use crate::fixture::{
        DIRECTIVE, assert_fails, columns, fixture, report_of, rerun_step, step, until_hung,
    };
    use core::time::Duration;
    use dx_testing::{read_json, write};
    use outside_repos::{ExpectFindings, Repo, count_repos, parse_list, select};
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;

    const LIST: &str = include_str!("../repos.json");

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn failed_step(name: &str, failure: &str) -> Value {
        json!({"step": name, "passed": false, "cold_ms": 0, "failure": failure})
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
        let notice = r#"{"event":"notice","severity":"warning","code":"wiring_failed","message":"lock not wired"}"#;
        let cases = [
            (
                "generate",
                format!("echo '{notice}'; echo 'dx: disk_low: 1 GB left' >&2; exit 1"),
                vec![
                    step("clone"),
                    step("init"),
                    failed_step("generate", "wiring_failed: lock not wired"),
                ],
            ),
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
    fn a_step_sees_the_android_sdk_only_when_the_runner_has_one() {
        for (name, sdk, script) in [
            (
                "outside-android",
                Some("/opt/android sdk"),
                "[ \"$ANDROID_HOME\" = \"/opt/android sdk\" ] || exit 5\n",
            ),
            (
                "outside-no-android",
                None,
                "[ -z \"${ANDROID_HOME+set}\" ] || exit 5\n",
            ),
        ] {
            let mut fixture = fixture(name, script);
            fixture.runner.android_home = sdk.map(Into::into);
            assert_eq!(
                report_of(&fixture)["repos"][0]["passed"],
                json!(true),
                "{name}"
            );
        }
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
            (
                "expect_failed_builds",
                json!([{"target": "//:cli", "reason": ""}]),
            ),
            (
                "unmasked_findings",
                json!([{"path": "a.js", "tool": "eslint", "reason": ""}]),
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
    fn a_step_of_the_first_runs_keeps_its_bazel_profile() {
        let mut fixture = fixture(
            "outside-profile",
            r#"mkdir -p "$HOME/base"
[ "$1" = info ] || echo "$1" > "$HOME/base/command.profile.gz"
"#,
        );
        fixture.repo.expect_findings = Some(ExpectFindings {
            tools: ["ruff".to_owned()].into(),
            reason: "finds an import".to_owned(),
        });
        drop(report_of(&fixture));
        let profile = fixture.runner.out.join("logs/greeter/baseline.profile.gz");
        assert_eq!(dx_testing::read(&profile), "check\n");
    }

    #[test]
    fn a_step_that_hits_the_time_limit_keeps_its_log() {
        let mut fixture = fixture(
            "outside-timeout",
            "[ \"$1\" != generate ] || { echo loading; echo fetching >&2; : > \"${0%/*}/hung\"; exec sleep 600; }\n",
        );
        fixture.runner.wait = until_hung;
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
