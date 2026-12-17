use super::*;

const NOT_VERIFIED: &str = "not verified by the run that saved the baseline";

fn record(events: &[Value]) -> RunRecord {
    let mut record = RunRecord::default();
    for event in events {
        record.observe(event);
    }
    record
}

fn resolve_then_save(
    invocation: &Invocation,
    root: &Path,
    runner: &GitRunner,
    code: i32,
    run: &RunRecord,
) -> AffectedPlan {
    let cached = PersistentGraphQuery::new(runner);
    let (plan, pending) =
        resolve_plan(invocation, root, &cached, &mut Vec::new(), false).expect("plan");
    let mut err = Vec::new();
    save_baseline(code, pending, run, &mut err);
    assert_eq!(String::from_utf8_lossy(&err), "");
    plan
}

fn answers() -> GitRunner {
    let graph = graph();
    GitRunner::new(&[&graph, &graph, &graph, &graph, &graph, &graph])
}

#[test]
fn a_failed_test_is_selected_again_until_a_run_sees_it_pass() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let failed =
        record(&[json!({"event": "test_outcome", "target": "//a:t", "outcome": "failed"})]);
    let first = resolve_then_save(&invocation, root, &runner, 3, &failed);
    assert_eq!(first.targets, ["//a:t"]);
    let again = resolve_then_save(&invocation, root, &runner, 0, &RunRecord::default());
    assert!(again.changed_files.is_empty(), "{:?}", again.changed_files);
    assert_eq!(again.targets, ["//a:t"]);
    assert!(
        again
            .why
            .iter()
            .any(|why| why.target == "//a:t" && why.reason == NOT_VERIFIED),
        "{:?}",
        again.why
    );
    let green = resolve_then_save(&invocation, root, &runner, 0, &RunRecord::default());
    assert!(green.targets.is_empty(), "{:?}", green.targets);
}

#[test]
fn a_listed_manual_target_is_not_selected_again() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let failed = record(&[
        json!({"event": "test_outcome", "target": "//a:t", "outcome": "failed"}),
        json!({"event": "test_outcome", "target": "//a:m", "outcome": "failed"}),
    ]);
    let _first = resolve_then_save(&invocation, root, &runner, 3, &failed);
    let again = resolve_then_save(&invocation, root, &runner, 0, &RunRecord::default());
    assert_eq!(again.targets, ["//a:t"]);
}

#[test]
fn a_red_run_without_observed_results_keeps_every_selected_target() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["build", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let first = resolve_then_save(&invocation, root, &runner, 1, &RunRecord::default());
    let again = resolve_then_save(&invocation, root, &runner, 130, &RunRecord::default());
    assert_eq!(again.targets, first.targets);
    assert_ne!(again.targets, Vec::<String>::new());
}

#[test]
fn a_listed_target_that_no_longer_exists_is_dropped() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let failed = record(&[
        json!({"event": "build_failure", "target": "//gone:lib"}),
        json!({"event": "test_outcome", "target": "//a:t", "outcome": "passed"}),
    ]);
    let _first = resolve_then_save(&invocation, root, &runner, 1, &failed);
    let again = resolve_then_save(&invocation, root, &runner, 0, &RunRecord::default());
    assert!(again.targets.is_empty(), "{:?}", again.targets);
}

#[test]
fn an_interrupted_check_runs_every_phase_it_did_not_finish_again() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let interrupted = record(&[
        json!({"event": "phase_finished", "phase": "generate", "exit_code": 0}),
        json!({"event": "phase_finished", "phase": "format", "exit_code": 130}),
        json!({"event": "test_outcome", "target": "//a:t", "outcome": "passed", "cached": true}),
    ]);
    let first = resolve_then_save(&invocation, root, &runner, 130, &interrupted);
    assert_ne!(first.generate, Vec::<String>::new());
    assert_ne!(first.lint, Vec::<String>::new());
    let again = resolve_then_save(&invocation, root, &runner, 1, &RunRecord::default());
    assert!(again.generate.is_empty(), "{:?}", again.generate);
    assert!(again.tests.is_empty(), "{:?}", again.tests);
    assert_eq!(again.format, first.format);
    assert_eq!(again.lint, first.lint);
    assert_eq!(again.typecheck, first.typecheck);
}

#[test]
fn a_whole_repo_check_keeps_its_quality_phases_on_one_scope_with_carried_targets() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let failed = record(&[json!({"event": "build_failure", "target": "//a:lib"})]);
    let first = resolve_then_save(&invocation, root, &runner, 1, &failed);
    assert!(!first.whole_repo);
    assert_ne!(first.format, first.typecheck);
    write(root, ".bazelversion", "9.0.0\n").unwrap();
    let whole = resolve_then_save(&invocation, root, &runner, 0, &RunRecord::default());
    assert!(whole.whole_repo);
    assert_eq!(whole.generate, ["//..."]);
    assert_eq!(whole.format, ["//..."]);
    assert_eq!(whole.lint, ["//..."]);
    assert_eq!(whole.typecheck, ["//..."]);
    assert_eq!(whole.tests, ["//a:t"]);
}

#[test]
fn the_observer_passes_output_through_and_records_split_lines() {
    let mut out = Vec::new();
    let mut ignore = |_: &str, _: &RunRecord| {};
    let mut observed = Observed::new(&mut out, &mut ignore);
    let line = r#"{"event":"test_outcome","target":"//a:t","outcome":"passed"}"#;
    let (head, tail) = line.split_at(20);
    observed.write_all(head.as_bytes()).expect("write");
    observed.write_all(tail.as_bytes()).expect("write");
    observed.write_all(b"\nnot json\n").expect("write");
    let run = observed.into_record();
    assert_eq!(out, format!("{line}\nnot json\n").into_bytes());
    let selected = Unverified::from([(TARGETS.to_owned(), vec!["//a:t".to_owned()])]);
    assert!(run.unverified(&selected, 1).is_empty());
}

#[test]
fn a_stopped_run_keeps_only_the_tests_bazel_did_not_pass() {
    let dir = repo();
    let root = dir.path();
    write(root, "a/a.txt", "changed\n").unwrap();
    let invocation = args::parse(&cli::strings(&["test", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = answers();
    let tally = ActionTally::default();
    tally.record_passed(["//a:t".to_owned()].into());
    let stopped = passed_in(RunRecord::default(), &tally);
    let first = resolve_then_save(&invocation, root, &runner, 130, &stopped);
    assert_eq!(first.targets, ["//a:t"]);
    assert!(tally.take_passed().is_empty());
    let again = resolve_then_save(&invocation, root, &runner, 0, &RunRecord::default());
    assert!(again.targets.is_empty(), "{:?}", again.targets);
}

#[test]
fn a_test_reported_failed_stays_unverified_even_when_bazel_passed_it() {
    let failed =
        record(&[json!({"event": "test_outcome", "target": "//a:t", "outcome": "failed"})]);
    let tally = ActionTally::default();
    tally.record_passed(["//a:t".to_owned(), "//b:t".to_owned()].into());
    let run = passed_in(failed, &tally);
    let selected = Unverified::from([(
        TESTS.to_owned(),
        vec!["//a:t".to_owned(), "//b:t".to_owned(), "//c:t".to_owned()],
    )]);
    assert_eq!(
        run.unverified(&selected, 130),
        Unverified::from([(
            TESTS.to_owned(),
            vec!["//a:t".to_owned(), "//c:t".to_owned()]
        )])
    );
}
