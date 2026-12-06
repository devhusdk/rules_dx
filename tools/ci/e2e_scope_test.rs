//! Checks e2e scope.

#[cfg(test)]
mod tests {
    use e2e_scope::expect::{Expectation, judge};
    use e2e_scope::{lint_query, needed, shard};

    const EVERY_LINT_TEST: &str =
        r#"attr(tags, "\bdx-clippy-lint\b", tests(//...)) except attr(tags, "\bmanual\b", //...)"#;

    const NOT_VISIBLE: &str = "is not visible for loading";

    const SHARDS: u64 = 3;

    const WARNING: &str = "module 'mid' sets python.toolchain(...), which is ignored";

    fn started(affected: &str) -> String {
        format!(
            "{{\"event\":\"phase_started\",\"phase\":\"resolve\"}}\n{{\"command\":\"build\",\"event\":\"command_started\",\"affected\":{affected}}}\n{{\"event\":\"command_finished\"}}\n"
        )
    }

    fn lint_labels() -> String {
        let hosts = [
            "linux_x86_64",
            "linux_arm64",
            "macos_arm64",
            "macos_x86_64",
            "windows_x86_64",
            "windows_arm64",
        ];
        let mut labels = Vec::new();
        for package in 0u16..400 {
            for name in ["lib", "bin", "tests"] {
                labels.push(format!("//pkg{package}:{name}_lint_test"));
                for host in hosts {
                    labels.push(format!("//pkg{package}:{name}_{host}_lint_test"));
                }
            }
        }
        labels.join("\n")
    }

    #[test]
    fn a_change_that_reaches_no_module_file_skips_the_consumer() {
        let events = started(
            r#"{"base":"abc","changed_files":["docs/ci.md"],"targets":[],"widened":[],"whole_repo":false}"#,
        );
        assert_eq!(needed(&events), Ok(false));
    }

    #[test]
    fn a_change_that_reaches_the_module_files_runs_the_consumer() {
        let events = started(
            r#"{"base":"abc","changed_files":["rust/defs.bzl"],"targets":["//:module_srcs"],"widened":[],"whole_repo":false}"#,
        );
        assert_eq!(needed(&events), Ok(true));
    }

    #[test]
    fn a_change_under_the_ignored_consumer_tree_runs_the_consumer() {
        let events = started(
            r#"{"base":"abc","changed_files":["e2e/BUILD.bazel"],"targets":[],"widened":[],"whole_repo":false}"#,
        );
        assert_eq!(needed(&events), Ok(true));
    }

    #[test]
    fn a_change_that_selects_every_target_runs_the_consumer() {
        let events = started(
            r#"{"base":"abc","changed_files":["MODULE.bazel"],"targets":[],"widened":[],"whole_repo":true}"#,
        );
        assert_eq!(needed(&events), Ok(true));
    }

    #[test]
    fn a_path_that_only_starts_like_the_consumer_tree_does_not_count() {
        let events = started(
            r#"{"base":"abc","changed_files":["e2e.md"],"targets":[],"widened":[],"whole_repo":false}"#,
        );
        assert_eq!(needed(&events), Ok(false));
    }

    #[test]
    fn a_run_without_an_affected_plan_is_an_error() {
        for events in [
            "{\"event\":\"command_started\",\"command\":\"build\"}\n",
            "{\"event\":\"command_finished\"}\n",
            "not json\n",
        ] {
            let error = needed(events).unwrap_err();
            assert!(!error.is_empty(), "{events:?}");
        }
    }

    #[test]
    fn a_change_to_the_ci_inputs_runs_the_consumer() {
        for path in [
            ".github/workflows/ci.yml",
            ".github/actions/setup-bazel/action.yml",
        ] {
            let events = started(&format!(
                r#"{{"base":"abc","changed_files":["{path}"],"targets":[],"widened":[],"whole_repo":false}}"#
            ));
            assert_eq!(needed(&events), Ok(true), "{path}");
        }
    }

    #[test]
    fn a_path_that_only_starts_like_the_ci_inputs_does_not_count() {
        for path in [
            ".github/workflows/hosts.yml",
            ".github/actionsx/a.yml",
            "tools/dxx",
        ] {
            let events = started(&format!(
                r#"{{"base":"abc","changed_files":["{path}"],"targets":[],"widened":[],"whole_repo":false}}"#
            ));
            assert_eq!(needed(&events), Ok(false), "{path}");
        }
    }

    #[test]
    fn without_events_every_lint_test_runs() {
        assert_eq!(lint_query(None), Ok(Some(EVERY_LINT_TEST.to_owned())));
    }

    #[test]
    fn a_change_that_selects_every_target_runs_every_lint_test() {
        let events = started(
            r#"{"base":"abc","changed_files":["MODULE.bazel"],"targets":[],"widened":[],"whole_repo":true}"#,
        );
        assert_eq!(
            lint_query(Some(&events)),
            Ok(Some(EVERY_LINT_TEST.to_owned()))
        );
    }

    #[test]
    fn a_change_that_affects_no_target_runs_no_lint_test() {
        let events = started(
            r#"{"base":"abc","changed_files":["docs/ci.md"],"targets":[],"widened":[],"whole_repo":false}"#,
        );
        assert_eq!(lint_query(Some(&events)), Ok(None));
    }

    #[test]
    fn affected_targets_run_the_lint_tests_that_lint_them_directly() {
        let events = started(
            r#"{"base":"abc","changed_files":["cli/plan/src/lib.rs"],"targets":["//cli/plan:dx_plan","//cli:dx"],"widened":[],"whole_repo":false}"#,
        );
        assert_eq!(
            lint_query(Some(&events)),
            Ok(Some(
                r#"attr(tags, "\bdx-clippy-lint\b", tests(same_pkg_direct_rdeps(set("//cli/plan:dx_plan" "//cli:dx")))) except attr(tags, "\bmanual\b", //...)"#
                    .to_owned()
            ))
        );
    }

    #[test]
    fn the_shards_hold_every_lint_test_exactly_once() {
        let labels = lint_labels();
        let mut all: Vec<&str> = (0..SHARDS)
            .flat_map(|index| shard(&labels, index, SHARDS).expect("shard"))
            .collect();
        let mut expected: Vec<&str> = labels.lines().collect();
        all.sort_unstable();
        expected.sort_unstable();
        assert_eq!(all, expected);
    }

    #[test]
    fn the_shards_are_about_the_same_size() {
        let labels = lint_labels();
        let sizes: Vec<usize> = (0..SHARDS)
            .map(|index| shard(&labels, index, SHARDS).expect("shard").len())
            .collect();
        let most = sizes.iter().copied().max().expect("shards");
        let least = sizes.iter().copied().min().expect("shards");
        let tolerance = labels.lines().count().checked_div(50).expect("nonzero");
        assert!(most.abs_diff(least) <= tolerance, "{sizes:?}");
    }

    #[test]
    fn a_shard_does_not_depend_on_the_order_of_the_list() {
        let labels = lint_labels();
        let reversed = labels.lines().rev().collect::<Vec<&str>>().join("\n");
        let mut forward = shard(&labels, 1, SHARDS).expect("shard");
        let mut backward = shard(&reversed, 1, SHARDS).expect("shard");
        forward.sort_unstable();
        backward.sort_unstable();
        assert_eq!(forward, backward);
    }

    #[test]
    fn a_shard_that_does_not_exist_is_an_error() {
        assert_eq!(
            shard("//a:b_lint_test\n", 3, 3),
            Err("shard 3 of 3 does not exist".to_owned())
        );
        assert_eq!(
            shard("//a:b_lint_test\n", 0, 0),
            Err("shard 0 of 0 does not exist".to_owned())
        );
    }

    #[test]
    fn a_lint_scope_without_an_affected_plan_is_an_error() {
        let numeric_target = started(
            r#"{"base":"abc","changed_files":[],"targets":[1],"widened":[],"whole_repo":false}"#,
        );
        for events in [
            "{\"event\":\"command_started\",\"command\":\"build\"}\n",
            "not json\n",
            numeric_target.as_str(),
        ] {
            assert!(lint_query(Some(events)).is_err(), "{events:?}");
        }
    }

    #[test]
    fn a_failing_run_that_names_the_error_meets_the_fails_expectation() {
        let output = "ERROR: file is not visible for loading";
        assert_eq!(
            judge(Expectation::Fails, false, NOT_VISIBLE, output),
            Ok(())
        );
    }

    #[test]
    fn a_run_that_succeeds_or_fails_for_another_reason_breaks_the_fails_expectation() {
        assert!(judge(Expectation::Fails, true, NOT_VISIBLE, NOT_VISIBLE).is_err());
        assert!(
            judge(
                Expectation::Fails,
                false,
                NOT_VISIBLE,
                "ERROR: no such package"
            )
            .is_err()
        );
    }

    #[test]
    fn one_warning_on_a_successful_run_meets_the_warns_once_expectation() {
        let output = format!("{WARNING} ignored\nINFO: done");
        assert_eq!(
            judge(Expectation::WarnsOnce, true, WARNING, &output),
            Ok(())
        );
    }

    #[test]
    fn no_warning_a_repeated_warning_or_a_failed_run_breaks_the_warns_once_expectation() {
        let twice = format!("{WARNING}\n{WARNING}");
        assert!(judge(Expectation::WarnsOnce, true, WARNING, "INFO: done").is_err());
        assert!(judge(Expectation::WarnsOnce, true, WARNING, &twice).is_err());
        assert!(judge(Expectation::WarnsOnce, false, WARNING, WARNING).is_err());
    }

    #[test]
    fn the_mode_word_selects_the_expectation() {
        assert_eq!(Expectation::parse("fails"), Ok(Expectation::Fails));
        assert_eq!(Expectation::parse("warns-once"), Ok(Expectation::WarnsOnce));
        assert_eq!(Expectation::parse("warns").ok(), None);
    }
}
