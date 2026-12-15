#[cfg(test)]
mod tests {
    use serde_json::Value;

    const EXPECTED: [&str; 2] = [
        ".github/workflows/ci.yml:check",
        ".github/workflows/docs.yml:docs",
    ];

    fn runs_on_changes(triggers: &Value) -> bool {
        triggers.get("pull_request").is_some()
            || triggers.get("pull_request_target").is_some()
            || triggers.get("merge_group").is_some()
            || triggers.get("push").is_some_and(pushes_branches)
    }

    fn pushes_branches(push: &Value) -> bool {
        let names = |keys: [&str; 2]| keys.iter().any(|key| push.get(key).is_some());
        names(["branches", "branches-ignore"]) || !names(["tags", "tags-ignore"])
    }

    fn triggers_of(yaml: &str) -> Value {
        ci_workflow::parse("in-memory triggers", yaml).expect("triggers parse")
    }

    #[test]
    fn changes_run_one_check_job_and_one_docs_job() {
        let mut found = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            let triggers = ci_workflow::triggers(&path).expect("workflow has triggers");
            if !runs_on_changes(&triggers) {
                continue;
            }
            for (job, _) in ci_workflow::jobs_of(&document) {
                found.push(format!("{path}:{job}"));
            }
        }
        found.sort();
        assert_eq!(found, EXPECTED);
    }

    #[test]
    fn push_and_target_triggers_count() {
        for yaml in [
            "push:",
            "push:\n  branches: [main]",
            "push:\n  paths: [docs/**]",
            "push:\n  branches: [main]\n  paths: [docs/**]",
            "push:\n  branches-ignore: [wip]",
            "pull_request_target:",
            "pull_request:",
            "merge_group:",
        ] {
            assert!(runs_on_changes(&triggers_of(yaml)), "{yaml} must count");
        }
    }

    #[test]
    fn other_triggers_do_not_count() {
        for yaml in [
            "push:\n  tags: ['v*']",
            "push:\n  tags-ignore: ['v*']",
            "schedule:\n  - cron: '0 0 * * *'",
            "workflow_dispatch:",
            "workflow_call:",
        ] {
            assert!(
                !runs_on_changes(&triggers_of(yaml)),
                "{yaml} must not count"
            );
        }
    }

    fn check_job() -> Value {
        ci_workflow::job(".github/workflows/ci.yml", "check").expect("check job")
    }

    fn text_at<'job>(job: &'job Value, pointer: &str) -> &'job str {
        job.pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("check job has no string at {pointer}"))
    }

    #[test]
    fn the_check_job_keeps_the_host_name_the_ruleset_requires() {
        assert_eq!(
            text_at(&check_job(), "/name"),
            "check (${{ matrix.platform }})"
        );
    }

    fn dx_check_step() -> Value {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        steps
            .into_iter()
            .find(|step| step.get("name").and_then(Value::as_str) == Some("dx check"))
            .expect("dx check step")
    }

    #[test]
    fn a_change_checks_every_test_it_affects_whatever_the_tags() {
        assert_eq!(text_at(&check_job(), "/env/TESTS"), "--test_tag_filters=");
        assert_eq!(
            text_at(&dx_check_step(), "/env/SCOPE"),
            "${{ github.event_name == 'merge_group' && '--affected' || (github.event_name != 'pull_request' && matrix.platform == 'linux_x86_64' && '--coverage --affected --output=json') || '--affected --output=json' }}"
        );
    }

    #[test]
    fn main_publishes_the_baseline_from_the_one_dx_check_run() {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let runs: Vec<&Value> = steps
            .iter()
            .filter(|step| {
                step.get("run").and_then(Value::as_str)
                    == Some("tools/ci/disk_watch.sh tools/ci/check.sh")
            })
            .collect();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(
            text_at(&dx_check_step(), "/if"),
            "${{ !cancelled() && steps.setup.outcome == 'success' }}"
        );
    }

    #[test]
    fn the_check_stops_before_the_job_timeout_from_the_job_start() {
        assert_eq!(
            text_at(&dx_check_step(), "/env/DX_JOB_TIMEOUT_MINUTES"),
            text_at(&check_job(), "/timeout-minutes")
        );
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let first = steps.first().expect("check steps");
        assert_eq!(
            text_at(first, "/run"),
            "echo \"DX_JOB_STARTED=$(date +%s)\" >> \"$GITHUB_ENV\""
        );
    }

    #[test]
    fn only_a_pull_request_checks_out_its_base_and_names_it_origin_head() {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let at = steps
            .iter()
            .position(|step| {
                step.get("uses")
                    .and_then(Value::as_str)
                    .is_some_and(|uses| uses.starts_with("actions/checkout@"))
            })
            .expect("checkout step");
        assert_eq!(
            text_at(&steps[at], "/with/fetch-depth"),
            "${{ github.event_name == 'pull_request' && 2 || 1 }}"
        );
        let pin = &steps[at + 1];
        assert_eq!(
            text_at(pin, "/if"),
            "${{ github.event_name == 'pull_request' }}"
        );
        assert_eq!(
            text_at(pin, "/run"),
            "git update-ref \"refs/remotes/origin/$GITHUB_BASE_REF\" 'HEAD^1'\ngit symbolic-ref refs/remotes/origin/HEAD \"refs/remotes/origin/$GITHUB_BASE_REF\"\n"
        );
    }

    #[test]
    fn only_a_fork_pull_request_reads_the_cache_without_writing_it() {
        let document = ci_workflow::document(".github/workflows/ci.yml").expect("ci.yml parses");
        let config = text_at(&document, "/env/BAZEL_CONFIG");
        for needle in [
            "github.ref_name != github.event.repository.default_branch",
            "github.event_name != 'merge_group'",
            "github.event.pull_request.head.repo.full_name != github.repository",
            "'--config=ci --config=ci-pr'",
        ] {
            assert!(config.contains(needle), "{needle} in {config}");
        }
        for path in [
            ".github/workflows/reusable-consumer.yml",
            ".github/workflows/reusable-docs.yml",
        ] {
            let called = ci_workflow::document(path).expect("workflow parses");
            let called_config = text_at(&called, "/env/BAZEL_CONFIG");
            assert!(
                called_config.contains("github.event.pull_request.head.repo.full_name != github.repository && '--config=ci --config=ci-pr'"),
                "{path}: {called_config}"
            );
        }
    }

    #[test]
    fn only_the_default_branch_publishes_the_baseline() {
        assert_eq!(
            text_at(&check_job(), "/env/DX_BASELINE_PUBLISH"),
            "${{ github.ref_name == github.event.repository.default_branch }}"
        );
    }

    #[test]
    fn a_push_to_main_runs_the_check_and_only_pull_requests_cancel() {
        let document = ci_workflow::document(".github/workflows/ci.yml").expect("ci.yml parses");
        let triggers = ci_workflow::triggers(".github/workflows/ci.yml").expect("triggers");
        assert_eq!(
            triggers.pointer("/push/branches"),
            Some(&serde_json::json!(["main"]))
        );
        assert_eq!(
            text_at(&document, "/concurrency/cancel-in-progress"),
            "${{ github.event_name == 'pull_request' }}"
        );
    }

    #[test]
    fn the_consumer_runs_as_tests_inside_dx_check() {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let outside: Vec<String> = steps
            .iter()
            .filter(|step| {
                step.get("working-directory").is_some()
                    || ci_workflow::step_code(step)
                        .iter()
                        .any(|line| line.contains("e2e"))
            })
            .map(|step| {
                step.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            })
            .collect();
        assert_eq!(outside, Vec::<String>::new());
    }

    #[test]
    fn a_push_that_changes_a_published_api_crate_publishes_the_docs() {
        let paths: Vec<String> = ci_workflow::triggers(".github/workflows/docs.yml")
            .expect("docs triggers")
            .pointer("/push/paths")
            .and_then(Value::as_array)
            .expect("docs.yml runs on a push to listed paths")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let api = dx_testing::read_runfiles("tools/docs/site/user/api.bzl");
        let packages: Vec<&str> = api
            .split('"')
            .filter_map(|text| text.strip_prefix("//"))
            .filter_map(|label| label.split_once(':'))
            .map(|(package, _)| package)
            .collect();
        assert!(!packages.is_empty(), "api.bzl lists no crate:\n{api}");
        // Each crate keeps its sources under src/ in its package.
        let uncovered: Vec<&str> = packages
            .into_iter()
            .filter(|package| {
                let sources = format!("{package}/src/");
                !paths.iter().any(|path| {
                    path.strip_suffix("**")
                        .is_some_and(|prefix| sources.starts_with(prefix))
                })
            })
            .collect();
        assert_eq!(
            uncovered,
            Vec::<&str>::new(),
            "docs.yml publishes their API reference but does not run when they change"
        );
    }

    #[test]
    fn the_book_publishes_through_the_consumer_docs_workflow() {
        let job = ci_workflow::job(".github/workflows/docs.yml", "docs").expect("docs job");
        assert_eq!(
            text_at(&job, "/uses"),
            "./.github/workflows/reusable-docs.yml"
        );
        assert_eq!(job.pointer("/with/publish"), Some(&Value::Bool(true)));
        let paths = ci_workflow::triggers(".github/workflows/docs.yml")
            .expect("docs triggers")
            .pointer("/push/paths")
            .cloned()
            .expect("docs.yml runs on a push to listed paths");
        let reusable = Value::from(".github/workflows/reusable-docs.yml");
        assert!(
            paths
                .as_array()
                .is_some_and(|paths| paths.contains(&reusable)),
            "a change to reusable-docs.yml must publish the book: {paths}"
        );
    }

    #[test]
    fn only_nightly_calls_the_check_workflow() {
        let mut callers = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, body) in ci_workflow::jobs_of(&document) {
                if body.get("uses").and_then(Value::as_str) == Some("./.github/workflows/ci.yml") {
                    callers.push(format!("{path}:{job}"));
                }
            }
        }
        assert_eq!(callers, [".github/workflows/nightly.yml:ci"]);
    }

    fn level(value: &Value) -> u8 {
        match value.as_str().map(|text| text.trim_end_matches("-all")) {
            Some("write") => 2,
            Some("read") => 1,
            _ => 0,
        }
    }

    fn granted<'doc>(document: &'doc Value, job: &'doc Value) -> &'doc Value {
        job.get("permissions")
            .or_else(|| document.get("permissions"))
            .unwrap_or(&Value::Null)
    }

    fn missing_grants(grants: &Value, workflow: &Value) -> Vec<String> {
        let mut missing = Vec::new();
        for (job, body) in ci_workflow::jobs_of(workflow) {
            let Some(asked) = granted(workflow, body).as_object() else {
                continue;
            };
            for (scope, wanted) in asked {
                let has = if grants.is_string() {
                    level(grants)
                } else {
                    level(&grants[scope.as_str()])
                };
                if has < level(wanted) {
                    missing.push(format!(
                        "{job} needs {scope}: {}",
                        wanted.as_str().unwrap_or("")
                    ));
                }
            }
        }
        missing
    }

    #[test]
    fn a_caller_that_grants_less_than_a_called_job_asks_fails_to_start() {
        let parse = |yaml: &str| ci_workflow::parse("in-memory workflow", yaml).expect("parses");
        let workflow = parse(
            "jobs:\n  check:\n    permissions: {contents: read}\n  publish:\n    permissions: {contents: read, pages: write}",
        );
        for (grants, expected) in [
            ("{contents: read, pages: write}", vec![]),
            ("write-all", vec![]),
            (
                "{contents: read, pages: read}",
                vec!["publish needs pages: write"],
            ),
            ("{contents: read}", vec!["publish needs pages: write"]),
            ("read-all", vec!["publish needs pages: write"]),
        ] {
            assert_eq!(
                missing_grants(&parse(grants), &workflow),
                expected,
                "{grants}"
            );
        }
    }

    #[test]
    fn local_callers_grant_every_permission_the_called_jobs_ask_for() {
        let workflows = ci_workflow::all().expect("workflows parse");
        let mut missing = Vec::new();
        for (path, document) in &workflows {
            for (job, body) in ci_workflow::jobs_of(document) {
                let Some(target) = body
                    .get("uses")
                    .and_then(Value::as_str)
                    .and_then(|uses| uses.strip_prefix("./"))
                else {
                    continue;
                };
                let (_, called) = workflows
                    .iter()
                    .find(|(candidate, _)| candidate == target)
                    .unwrap_or_else(|| {
                        panic!("{path}:{job} calls {target}, which is not a workflow")
                    });
                for gap in missing_grants(granted(document, body), called) {
                    missing.push(format!("{path}:{job} -> {target}: {gap}"));
                }
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }

    fn may_run_on_macos(job: &Value) -> bool {
        job.get("runs-on")
            .and_then(Value::as_str)
            .is_some_and(|runs_on| runs_on.contains("${{") || runs_on.contains("macos"))
    }

    #[test]
    fn jobs_that_may_run_on_macos_skip_gnu_sed_in_place_edits() {
        let mut found = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, body) in ci_workflow::jobs_of(&document) {
                if !may_run_on_macos(body) {
                    continue;
                }
                for step in ci_workflow::steps_of(body) {
                    if ci_workflow::step_code(step)
                        .iter()
                        .any(|code| code.contains("sed -i"))
                    {
                        found.push(format!("{path}:{job}"));
                    }
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }

    fn may_run_on_windows(job: &Value) -> bool {
        job.get("runs-on")
            .and_then(Value::as_str)
            .is_some_and(|runs_on| runs_on.contains("${{") || runs_on.contains("windows"))
    }

    #[test]
    fn jobs_that_may_run_on_windows_keep_double_slash_arguments() {
        let mut missing = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, body) in ci_workflow::jobs_of(&document) {
                let excluded = [&document, body]
                    .into_iter()
                    .any(|scope| scope["env"]["MSYS2_ARG_CONV_EXCL"] == "//");
                if may_run_on_windows(body) && !excluded {
                    missing.push(format!("{path}:{job}"));
                }
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }
}
