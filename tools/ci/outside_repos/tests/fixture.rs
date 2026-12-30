use dx_process_core::lifecycle::ProcessTree;
use dx_testing::{read_json, shell_script, write};
use outside_repos::{Repo, Runner};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::Duration;

pub(crate) const BAZEL: &str = r#"if [ "$1" = query ]; then echo //:greeter; echo //:other; fi
[ "$1" = info ] || exit 0
mkdir -p "$HOME/base/external/rules_a" "$HOME/base/external/rules_b" "$HOME/cache/content_addressable/sha256/1"
: > "$HOME/base/external/@rules_a.marker"
printf 12345 > "$HOME/cache/content_addressable/sha256/1/file"
chmod 500 "$HOME/base/external/rules_a"
echo "output_base: $HOME/base"
echo "repository_cache: $HOME/cache"
"#;

pub(crate) const FINISHED: &str =
    r#"{"event":"command_finished","exit_code":0,"results_complete":true}"#;

pub(crate) struct Fixture {
    _scratch: dx_test_scratch::TempDir,
    pub(crate) repo: Repo,
    pub(crate) runner: Runner,
}

pub(crate) fn fixture(name: &str, dx: &str) -> Fixture {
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
            expect_failed_builds: Vec::new(),
            expect_findings: None,
            unmasked_findings: Vec::new(),
            user_steps: Vec::new(),
            user_moves: Vec::new(),
            accept_licenses: Vec::new(),
            allow_warnings: None,
        },
        runner: Runner {
            dx: tools.join("dx"),
            rules_dx: checkout,
            out,
            path: dx_test_git::path_with_git([tools]),
            runner_environment: Some("github-hosted".into()),
            android_home: None,
            scratch: None,
            step_timeout: outside_repos::STEP_TIMEOUT,
            repo_timeout: outside_repos::REPO_TIMEOUT,
            wait: outside_repos::wait_within,
            settle: outside_repos::dump_grace,
        },
        _scratch: scratch,
    }
}

pub(crate) fn until_hung(
    tree: &mut ProcessTree,
    step: &Command,
    _limit: Duration,
) -> Option<ExitStatus> {
    let hung = Path::new(step.get_program()).with_file_name("hung");
    loop {
        if let Some(status) = tree.wait_within(Duration::from_millis(50)) {
            return Some(status);
        }
        if hung.exists() {
            fs::remove_file(&hung).expect("remove the marker");
            return None;
        }
    }
}

pub(crate) fn drop_times(report: &mut Value) {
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

pub(crate) fn report_of(fixture: &Fixture) -> Value {
    let report = fixture
        .runner
        .run(core::slice::from_ref(&fixture.repo))
        .expect("the runner finishes");
    let mut json = read_json(&fixture.runner.out.join("report.json")).expect("report.json");
    assert_eq!(json["repos"][0]["passed"], json!(report.passed()));
    drop_times(&mut json);
    json
}

pub(crate) fn columns(summary: &str, row: &str) -> usize {
    summary
        .lines()
        .find(|line| line.starts_with(row))
        .map_or(0, |line| line.replace("\\|", "").matches('|').count())
}

pub(crate) fn step(name: &str) -> Value {
    json!({"step": name, "passed": true, "cold_ms": 0})
}

pub(crate) fn rerun_step(name: &str) -> Value {
    json!({"step": name, "passed": true, "cold_ms": 0, "warm_ms": 0})
}

pub(crate) fn step_of(report: &Value, name: &str) -> Value {
    report["repos"][0]["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|step| step["step"] == json!(name))
        .cloned()
        .expect(name)
}

pub(crate) fn assert_fails(report: &Value, name: &str, want: &str) {
    let step = step_of(report, name);
    assert_eq!(step["passed"], json!(false), "{want}");
    let failure = step["failure"].as_str().expect("a failure");
    assert!(failure.contains(want), "{want}: {failure}");
    assert_eq!(report["repos"][0]["passed"], json!(false));
}

pub(crate) const DIRECTIVE: &str = "# gazelle:dx_ignore_import python fast";
