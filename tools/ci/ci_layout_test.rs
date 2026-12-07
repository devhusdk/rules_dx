//! Checks that a pull request, a push to a branch and the merge queue run only the `check` job of `ci.yml` and the `docs` job of `docs.yml`, and that plain Bazel steps on Windows run with the bash dx uses.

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

    // A push filtered to tags alone never fires for a branch push; `paths` or no filter does.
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
}
