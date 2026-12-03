use e2e_scope::needed;

fn started(affected: &str) -> String {
    format!(
        "{{\"event\":\"phase_started\",\"phase\":\"resolve\"}}\n{{\"command\":\"build\",\"event\":\"command_started\",\"affected\":{affected}}}\n{{\"event\":\"command_finished\"}}\n"
    )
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
        r#"{"base":"abc","changed_files":["e2e/consumer/BUILD.bazel"],"targets":[],"widened":[],"whole_repo":false}"#,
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
    assert!(needed("{\"event\":\"command_started\",\"command\":\"build\"}\n").is_err());
    assert!(needed("{\"event\":\"command_finished\"}\n").is_err());
    assert!(needed("not json\n").is_err());
}
