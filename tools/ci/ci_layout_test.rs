extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use serde_json::Value;

    const EXPECTED: [&str; 3] = [
        ".github/workflows/ci.yml:check",
        ".github/workflows/docs.yml:docs",
        ".github/workflows/main.yml:ci",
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
    fn changes_run_the_check_job_and_one_docs_job() {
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
    fn only_a_main_run_splits_the_check_job_into_shards() {
        let job = check_job();
        assert_eq!(
            text_at(&job, "/strategy/matrix/shard"),
            "${{ fromJSON(inputs.mode == 'main' && '[0,1,2,3]' || '[0]') }}"
        );
        assert_eq!(
            text_at(&job, "/name"),
            "check (${{ matrix.platform }}${{ inputs.mode == 'main' && format(', shard {0}', matrix.shard) || '' }})",
            "a pull request keeps the check (<host>) name the ruleset requires"
        );
        assert_eq!(
            text_at(&job, "/env/CHECK_SHARDS"),
            "${{ inputs.mode == 'main' && startsWith(matrix.platform, 'linux') && 4 || 1 }}"
        );
        assert_eq!(text_at(&job, "/env/CHECK_SHARD"), "${{ matrix.shard }}");
    }

    #[test]
    fn only_linux_runs_shards_so_the_matrix_drops_the_other_hosts_shards() {
        let job = check_job();
        let excluded: BTreeSet<(String, u64)> = job
            .pointer("/strategy/matrix/exclude")
            .and_then(Value::as_array)
            .expect("matrix excludes")
            .iter()
            .map(|entry| {
                (
                    entry
                        .get("platform")
                        .and_then(Value::as_str)
                        .expect("platform")
                        .to_owned(),
                    entry.get("shard").and_then(Value::as_u64).expect("shard"),
                )
            })
            .collect();
        let expected = [
            "macos_arm64",
            "macos_x86_64",
            "windows_x86_64",
            "windows_arm64",
        ]
        .into_iter()
        .flat_map(|platform| [1, 2, 3].map(|shard| (platform.to_owned(), shard)))
        .collect();
        assert_eq!(excluded, expected);
    }

    #[test]
    fn a_pull_request_checks_linux_x86_64_and_everything_else_checks_every_host() {
        let job = check_job();
        assert_eq!(
            text_at(&job, "/strategy/matrix/platform"),
            r#"${{ fromJSON(github.event_name == 'pull_request' && '["linux_x86_64"]' || '["linux_x86_64","linux_arm64","macos_arm64","macos_x86_64","windows_x86_64","windows_arm64"]') }}"#
        );
    }

    #[test]
    fn a_main_run_gives_every_shard_the_room_to_finish_and_warm_the_cache() {
        let job = check_job();
        let timeout = text_at(&job, "/timeout-minutes");
        assert!(
            timeout.starts_with("${{ inputs.mode == 'main' && 120 || "),
            "{timeout}"
        );
    }

    #[test]
    fn the_consumer_runs_once_per_run_in_shard_zero() {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let decide = steps
            .iter()
            .find(|step| {
                step.get("name").and_then(Value::as_str) == Some("Decide whether the consumer runs")
            })
            .expect("decide step");
        let code = ci_workflow::step_code(decide).join("\n");
        assert!(
            code.contains(
                r#"if [[ "$CHECK_SHARD" != 0 || "$GITHUB_EVENT_NAME" == pull_request ]]; then"#
            ) && code.contains("needed=false"),
            "{code}"
        );
    }

    #[test]
    fn plain_bazel_on_windows_gets_the_bash_dx_uses_before_its_first_plain_step() {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let position = |name: &str| {
            steps
                .iter()
                .position(|step| step.get("name").and_then(Value::as_str) == Some(name))
                .unwrap_or_else(|| panic!("no step named {name}"))
        };
        let align = position("Give plain Bazel the bash dx runs Bazel with");
        assert!(position("dx check") < align);
        assert!(align < position("Decide whether the consumer runs"));
        assert!(
            align < position("Stop the root workspace server before the consumer starts its own")
        );
        let code = ci_workflow::step_code(&steps[align]).join("\n");
        assert!(
            code.contains("BAZEL_SH=") && code.contains("$GITHUB_ENV"),
            "{code}"
        );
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
