#[cfg(test)]
mod tests {
    use dx_testing::{read_json, shell_script, write};
    use outside_repos::{Repo, Runner, parse_list, select};
    use serde_json::{Value, json};
    use std::fs;
    use std::path::Path;

    const LIST: &str = include_str!("../repos.json");
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    const BAZEL: &str = r#"[ "$1" = info ] || exit 0
mkdir -p "$HOME/base/external/rules_a" "$HOME/base/external/rules_b" "$HOME/cache/content_addressable/sha256/1"
: > "$HOME/base/external/@rules_a.marker"
printf 12345 > "$HOME/cache/content_addressable/sha256/1/file"
chmod 500 "$HOME/base/external/rules_a"
echo "output_base: $HOME/base"
echo "repository_cache: $HOME/cache"
"#;

    struct Fixture {
        _scratch: dx_test_scratch::TempDir,
        repo: Repo,
        runner: Runner,
    }

    fn fixture(name: &str, dx: &str) -> Fixture {
        let (scratch, work) = dx_testing::canonical_tempdir(name);
        let source = work.join("greeter");
        write(&source.join("greeter.py"), "print(\"hello\")\n");
        dx_test_git::init_main(&source, &work);
        dx_test_git::commit_all(&source, &work, "greeter");
        let commit = dx_test_git::git_ok(&source, &work, &["rev-parse", "HEAD"]);
        let tools = work.join("bin");
        let checkout = work.join("rules_dx");
        let out = work.join("out");
        fs::create_dir_all(&out).expect("create the report directory");
        shell_script(&tools.join("bazel"), BAZEL);
        shell_script(
            &tools.join("dx"),
            &format!(
                r#"[ -z "${{CARGO_MANIFEST_DIR-}}${{TEST_TMPDIR-}}" ] || exit 90
[ -f greeter.py ] || exit 91
case "$1" in
  init) echo 'module(name = "my_project")' > MODULE.bazel ;;
  *)
    case "$(cat MODULE.bazel)" in
      *'path = "{}"'*) ;;
      *) exit 92 ;;
    esac
    ;;
esac
{dx}"#,
                checkout.display()
            ),
        );
        Fixture {
            repo: Repo {
                url: source.display().to_string(),
                commit,
                languages: vec!["python".to_owned()],
            },
            runner: Runner {
                dx: tools.join("dx"),
                rules_dx: checkout,
                out,
                path: dx_testing::path_with_system_tools(&tools),
                scratch: work,
            },
            _scratch: scratch,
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
                    "passed": true,
                    "steps": [
                        step("clone"),
                        step("init"),
                        step("generate"),
                        rerun_step("check"),
                        rerun_step("test"),
                    ],
                    "fetched": {"external_repos": 2, "downloaded_bytes": 5},
                }],
                "languages": {"python": {"passed": 1, "repos": 1}},
            })
        );
    }

    #[test]
    fn the_report_names_the_first_failing_step_and_why() {
        let finding = r#"{"event":"diagnostic","severity":"error","tool":"ruff","message":"unused | import"}"#;
        let error = r#"{"event":"error","code":"fetch_failed","message":"no route"}"#;
        let cases = [
            (
                "init",
                "echo 'dx: init_failed: no license' >&2; exit 1".to_owned(),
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
                    failed_step("generate", "fetch_failed: no route"),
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
    }

    #[test]
    fn the_scratch_directory_is_removed() {
        let fixture = fixture("outside-clean", "pwd >&2\n");
        let _report = report_of(&fixture);
        let log = fixture.runner.out.join("logs/greeter/test.stderr");
        let repo = dx_testing::read(&log);
        assert!(!Path::new(repo.trim()).exists(), "{repo}");
    }
}
