extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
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
    fn only_a_push_splits_the_check_job_into_shards() {
        let job = check_job();
        assert_eq!(
            text_at(&job, "/strategy/matrix/shard"),
            "${{ fromJSON(github.event_name == 'push' && '[0,1,2,3]' || '[0]') }}"
        );
        assert_eq!(
            text_at(&job, "/name"),
            "check (${{ matrix.platform }}${{ github.event_name == 'push' && format(', shard {0}', matrix.shard) || '' }})",
            "a pull request keeps the check (<host>) name the ruleset requires"
        );
        assert_eq!(
            text_at(&job, "/env/CHECK_SHARDS"),
            "${{ github.event_name == 'push' && (startsWith(matrix.platform, 'macos') && 2 || 4) || 1 }}"
        );
        assert_eq!(text_at(&job, "/env/CHECK_SHARD"), "${{ matrix.shard }}");
    }

    #[test]
    fn macos_runs_two_shards_so_its_matrix_drops_the_other_two() {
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
        let expected = ["macos_arm64", "macos_x86_64"]
            .into_iter()
            .flat_map(|platform| [2, 3].map(|shard| (platform.to_owned(), shard)))
            .collect();
        assert_eq!(excluded, expected);
    }

    #[test]
    fn a_push_gives_every_shard_the_room_to_finish_and_warm_the_cache() {
        let job = check_job();
        let timeout = text_at(&job, "/timeout-minutes");
        assert!(
            timeout.starts_with("${{ github.event_name == 'push' && 120 || "),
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
            code.contains(r#"elif [ "$CHECK_SHARD" = 0 ]; then"#) && code.contains("needed=false"),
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
