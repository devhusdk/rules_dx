use super::baseline::Baseline;
use super::unverified::{
    COVERAGE_TESTS, FAILED, FORMAT, GENERATE, LINT, RunRecord, TARGETS, TESTS, TYPECHECK,
    Unverified, carried,
};
use serde_json::{Value, json};

fn listed(entries: &[(&str, &[&str])]) -> Unverified {
    entries
        .iter()
        .map(|(category, labels)| {
            (
                (*category).to_owned(),
                labels.iter().map(|label| (*label).to_owned()).collect(),
            )
        })
        .collect()
}

fn outcome(target: &str, outcome: &str) -> Value {
    json!({"event": "test_outcome", "target": target, "outcome": outcome, "final": true, "cached": false})
}

fn phase(label: &str, exit_code: i32) -> Value {
    json!({"event": "phase_finished", "phase": label, "exit_code": exit_code})
}

fn record(events: &[Value]) -> RunRecord {
    let mut record = RunRecord::default();
    for event in events {
        record.observe(event);
    }
    record
}

fn check_selection() -> Unverified {
    listed(&[
        (TESTS, &["//a:t", "//b:t"]),
        (COVERAGE_TESTS, &["//c:t"]),
        (FORMAT, &["//a:lib"]),
        (LINT, &["//a:lib"]),
        (TYPECHECK, &["//a:lib"]),
        (GENERATE, &["//a:all"]),
    ])
}

#[test]
fn a_green_run_leaves_nothing_unverified() {
    let selected = check_selection();
    assert_eq!(record(&[]).unverified(&selected, 0), Unverified::new());
    let red = record(&[outcome("//a:t", "failed")]);
    assert_eq!(red.unverified(&selected, 0), Unverified::new());
}

#[test]
fn a_failed_test_stays_and_a_test_seen_passing_leaves() {
    let run = record(&[
        outcome("//a:t", "passed"),
        outcome("//b:t", "failed"),
        phase("test", 3),
    ]);
    let selected = listed(&[(TESTS, &["//a:t", "//b:t"])]);
    assert_eq!(run.unverified(&selected, 3), listed(&[(TESTS, &["//b:t"])]));
}

#[test]
fn a_cached_pass_verifies_a_test() {
    let mut cached = outcome("//a:t", "passed");
    cached["cached"] = json!(true);
    let run = record(&[cached]);
    let selected = listed(&[(TARGETS, &["//a:t", "//a:lib"])]);
    assert_eq!(
        run.unverified(&selected, 1),
        listed(&[(TARGETS, &["//a:lib"])])
    );
}

#[test]
fn a_flaky_test_stays_until_a_run_sees_it_pass() {
    let selected = listed(&[(TESTS, &["//a:t"])]);
    let mut attempt = outcome("//a:t", "failed");
    attempt["final"] = json!(false);
    let flaky = record(&[attempt.clone(), outcome("//a:t", "flaky"), phase("test", 0)]);
    assert_eq!(flaky.unverified(&selected, 1), selected);
    let passed = record(&[attempt, outcome("//a:t", "passed"), phase("test", 0)]);
    assert_eq!(passed.unverified(&selected, 1), Unverified::new());
}

#[test]
fn a_timed_out_test_and_every_target_of_an_unfinished_phase_stay() {
    let run = record(&[
        phase("generate", 0),
        phase("format", 0),
        phase("lint", 130),
        outcome("//a:t", "timeout"),
    ]);
    assert_eq!(
        run.unverified(&check_selection(), 130),
        listed(&[
            (TESTS, &["//a:t", "//b:t"]),
            (COVERAGE_TESTS, &["//c:t"]),
            (LINT, &["//a:lib"]),
            (TYPECHECK, &["//a:lib"]),
        ])
    );
}

#[test]
fn a_passing_test_is_not_formatted_linted_or_typechecked_by_passing() {
    let run = record(&[outcome("//a:t", "passed"), phase("lint", 130)]);
    let selected = listed(&[
        (TESTS, &["//a:t"]),
        (COVERAGE_TESTS, &["//a:t"]),
        (FORMAT, &["//a:t"]),
        (LINT, &["//a:t"]),
        (TYPECHECK, &["//a:t"]),
    ]);
    assert_eq!(
        run.unverified(&selected, 130),
        listed(&[
            (COVERAGE_TESTS, &["//a:t"]),
            (FORMAT, &["//a:t"]),
            (LINT, &["//a:t"]),
            (TYPECHECK, &["//a:t"]),
        ])
    );
}

#[test]
fn a_phase_that_finished_clean_once_but_red_on_its_rerun_stays() {
    let run = record(&[phase("generate", 0), phase("rerun/generate", 1)]);
    let selected = listed(&[(GENERATE, &["//a:all"])]);
    assert_eq!(run.unverified(&selected, 1), selected);
}

#[test]
fn an_interrupted_run_keeps_every_target_it_did_not_see_pass() {
    let selected = check_selection();
    assert_eq!(record(&[]).unverified(&selected, 130), selected);
    let partial = record(&[phase("generate", 0), outcome("//a:t", "passed")]);
    assert_eq!(
        partial.unverified(&selected, 130),
        listed(&[
            (TESTS, &["//b:t"]),
            (COVERAGE_TESTS, &["//c:t"]),
            (FORMAT, &["//a:lib"]),
            (LINT, &["//a:lib"]),
            (TYPECHECK, &["//a:lib"]),
        ])
    );
}

#[test]
fn a_target_added_while_red_stays_until_it_passes() {
    let first = record(&[outcome("//a:t", "failed")]);
    let after_first = first.unverified(&listed(&[(TESTS, &["//a:t"])]), 3);
    assert_eq!(after_first, listed(&[(TESTS, &["//a:t"])]));
    let mut second_selection = carried(&after_first, |_, _| true);
    second_selection
        .entry(TESTS.to_owned())
        .or_default()
        .push("//new:t".to_owned());
    let second = record(&[
        outcome("//a:t", "passed"),
        json!({"event": "build_failure", "target": "//new:t"}),
    ]);
    let after_second = second.unverified(&second_selection, 1);
    assert_eq!(after_second, listed(&[(TESTS, &["//new:t"])]));
    let third = record(&[outcome("//new:t", "passed")]);
    assert_eq!(
        third.unverified(&carried(&after_second, |_, _| true), 3),
        Unverified::new()
    );
}

#[test]
fn a_failure_outside_the_selection_is_listed_as_failed() {
    let run = record(&[
        json!({"event": "build_failure", "target": "//dep:lib"}),
        json!({"event": "diagnostic", "severity": "error", "origins": [{"target": "//other:lib"}]}),
        json!({"event": "diagnostic", "severity": "warning", "origins": [{"target": "//warn:lib"}]}),
    ]);
    let selected = listed(&[(TARGETS, &["//a:bin"])]);
    assert_eq!(
        run.unverified(&selected, 1),
        listed(&[
            (FAILED, &["//dep:lib", "//other:lib"]),
            (TARGETS, &["//a:bin"])
        ])
    );
}

#[test]
fn a_deploy_step_that_succeeded_is_verified() {
    let mut run = RunRecord::default();
    run.verify("//a:push");
    let selected = listed(&[(TARGETS, &["//a:push", "//b:push"])]);
    assert_eq!(
        run.unverified(&selected, 1),
        listed(&[(TARGETS, &["//b:push"])])
    );
}

#[test]
fn only_targets_that_still_exist_are_carried() {
    let previous = listed(&[(TESTS, &["//gone:t", "//kept:t"]), (LINT, &["//gone:lib"])]);
    assert_eq!(
        carried(&previous, |_, label| label.starts_with("//kept")),
        listed(&[(TESTS, &["//kept:t"])])
    );
}

#[test]
fn a_baseline_keeps_its_unverified_targets() {
    let baseline = Baseline {
        unverified: listed(&[(TESTS, &["//a:t"])]),
        ..Baseline::default()
    };
    let decoded = Baseline::decode(&baseline.encode()).expect("decodes");
    assert_eq!(decoded.unverified, baseline.unverified);
}
