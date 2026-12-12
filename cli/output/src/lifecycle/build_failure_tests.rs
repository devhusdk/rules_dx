use super::{
    BuildFailureEvent, ChangedLineCoverageEvent, CoverageEvent, EVENTS, FailureDiagnostic,
    FailureRelated, build_failure_event, changed_line_coverage_event, coverage_event, schema,
};

fn sample() -> BuildFailureEvent {
    BuildFailureEvent {
        category: "compile_failed".to_owned(),
        configuration: None,
        count: 1,
        diagnostics: vec![FailureDiagnostic {
            code: Some("E0425".to_owned()),
            column: None,
            line: Some(3),
            message: "cannot find value".to_owned(),
            path: Some("a/lib.rs".to_owned()),
            related: Vec::new(),
            severity: "error".to_owned(),
        }],
        diagnostics_status: "parsed".to_owned(),
        diagnostics_total: 1,
        exit_code: Some(1),
        message: None,
        mnemonic: Some("Rustc".to_owned()),
        primary_output: None,
        stage: "compilation".to_owned(),
        target: Some("//a:lib".to_owned()),
        target_kind: "other".to_owned(),
        targets: Vec::new(),
        tool: Some("rustc".to_owned()),
    }
}

#[test]
fn missing_facts_are_left_out() {
    let event = build_failure_event(&sample()).expect("event");
    assert_eq!(event["event"], "build_failure");
    assert_eq!(event["record_version"], 1u64);
    assert_eq!(event["configuration"], "unknown");
    assert_eq!(event["action"]["primary_output"], "unknown");
    assert_eq!(event.get("count"), None);
    assert_eq!(event["action"]["exit_code"], 1i32);
    assert_eq!(event["diagnostics"]["items"][0]["code"], "E0425");
    assert_eq!(event["diagnostics"]["items"][0].get("column"), None);
}

fn related(role: &str, message: &str) -> FailureRelated {
    FailureRelated {
        applicability: None,
        column: None,
        line: None,
        message: message.to_owned(),
        path: None,
        replacement: None,
        role: role.to_owned(),
    }
}

#[test]
fn related_items_keep_their_order() {
    let mut failure = sample();
    let mut help = related("help", "use `x`");
    help.path = Some("a/lib.rs".to_owned());
    help.line = Some(3);
    help.replacement = Some("x".to_owned());
    help.applicability = Some("MaybeIncorrect".to_owned());
    failure.diagnostics[0].related = vec![related("label", "first"), help];
    let event = build_failure_event(&failure).expect("event");
    let items = &event["diagnostics"]["items"][0]["related"];
    assert_eq!(items[0]["role"], "label");
    assert_eq!(items[0]["message"], "first");
    assert_eq!(items[0].get("path"), None);
    assert_eq!(items[1]["role"], "help");
    assert_eq!(items[1]["path"], "a/lib.rs");
    assert_eq!(items[1]["line"], 3u64);
    assert_eq!(items[1].get("column"), None);
    assert_eq!(items[1]["replacement"], "x");
    assert_eq!(items[1]["applicability"], "MaybeIncorrect");
}

#[test]
fn empty_related_is_left_out_and_empty_role_is_refused() {
    let mut failure = sample();
    let event = build_failure_event(&failure).expect("event");
    assert_eq!(event["diagnostics"]["items"][0].get("related"), None);
    failure.diagnostics[0].related = vec![related("", "text")];
    let _error27 = build_failure_event(&failure).expect_err("expected an error");
}

#[test]
fn repeated_failures_carry_a_count_and_their_targets() {
    let mut failure = sample();
    failure.count = 3;
    failure.targets = vec!["//b:lib".to_owned(), "//c:lib".to_owned()];
    let event = build_failure_event(&failure).expect("event");
    assert_eq!(event["count"], 3u64);
    assert_eq!(event["targets"], serde_json::json!(["//b:lib", "//c:lib"]));
    failure.mnemonic = None;
    failure.exit_code = None;
    failure.diagnostics_status = "unknown".to_owned();
    let bare = build_failure_event(&failure).expect("bare");
    assert_eq!(bare["action"]["mnemonic"], "unknown");
    assert_eq!(bare["diagnostics"]["status"], "unknown");
}

#[test]
fn an_empty_stage_is_rejected() {
    let mut failure = sample();
    failure.stage.clear();
    let _error28 = build_failure_event(&failure).expect_err("expected an error");
}

fn coverage_fixture() -> CoverageEvent {
    CoverageEvent {
        cell: "linux_x86_64".to_owned(),
        collector: None,
        covered_lines: 7,
        dirty: false,
        dx_version: "1.2.3".to_owned(),
        eligible_files: 3,
        eligible_lines: 8,
        errors: 2,
        excluded_files: 1,
        excluded_lines: 2,
        minimum: Some(100),
        passed: false,
        raw_lines: 10,
        sha: None,
        support_files: 4,
        unsupported_files: 5,
    }
}

#[test]
fn coverage_event_names_candidate_and_collector_when_known() {
    let mut coverage = coverage_fixture();
    coverage.sha = Some("abc".to_owned());
    coverage.dirty = true;
    coverage.collector = Some("bazel 9.0.0".to_owned());
    let event = coverage_event(&coverage).expect("coverage");
    assert_eq!(event["sha"], "abc");
    assert_eq!(event["dirty"], true);
    assert_eq!(event["collector"], "bazel 9.0.0");
    let bare = coverage_event(&coverage_fixture()).expect("coverage");
    for key in ["sha", "dirty", "collector"] {
        assert_eq!(bare.get(key), None, "{key}: {bare}");
    }
}

#[test]
fn coverage_event_carries_every_count() {
    let event = coverage_event(&coverage_fixture()).expect("coverage");
    assert_eq!(
        event,
        serde_json::json!({
            "schema": schema(),
            "event": "coverage",
            "cell": "linux_x86_64",
            "covered_lines": 7u64,
            "eligible_lines": 8u64,
            "raw_lines": 10u64,
            "excluded_lines": 2u64,
            "eligible_files": 3u64,
            "support_files": 4u64,
            "excluded_files": 1u64,
            "unsupported_files": 5u64,
            "minimum": 100u64,
            "result": "fail",
            "errors": 2u64,
            "dx_version": "1.2.3",
        })
    );
}

fn changed_fixture() -> ChangedLineCoverageEvent {
    ChangedLineCoverageEvent {
        base: "origin/main".to_owned(),
        covered_lines: 3,
        dx_version: "1.2.3".to_owned(),
        eligible_lines: 4,
        merge_base: "abc123".to_owned(),
        minimum: 80,
        result: "incomplete".to_owned(),
        uncovered: vec![("src/a.rs".to_owned(), 7)],
        uninstrumented: vec!["src/b.rs".to_owned()],
    }
}

#[test]
fn changed_line_coverage_event_carries_the_gate() {
    let event = changed_line_coverage_event(&changed_fixture()).expect("event");
    assert_eq!(
        event,
        serde_json::json!({
            "schema": schema(),
            "event": "changed_line_coverage",
            "base": "origin/main",
            "merge_base": "abc123",
            "minimum": 80u64,
            "covered_lines": 3u64,
            "eligible_lines": 4u64,
            "uncovered": [{"path": "src/a.rs", "line": 7i32}],
            "uninstrumented": ["src/b.rs"],
            "result": "incomplete",
            "dx_version": "1.2.3",
        })
    );
    assert!(EVENTS.contains(&"changed_line_coverage"));
}

#[test]
fn changed_line_coverage_event_rejects_bad_fields() {
    let mut no_version = changed_fixture();
    no_version.dx_version.clear();
    let _error29 = changed_line_coverage_event(&no_version).expect_err("expected an error");
    let mut bad_result = changed_fixture();
    bad_result.result = "maybe".to_owned();
    let _error30 = changed_line_coverage_event(&bad_result).expect_err("expected an error");
    let mut bad_minimum = changed_fixture();
    bad_minimum.minimum = 101;
    let _error31 = changed_line_coverage_event(&bad_minimum).expect_err("expected an error");
    let mut bad_covered = changed_fixture();
    bad_covered.covered_lines = 5;
    let _error32 = changed_line_coverage_event(&bad_covered).expect_err("expected an error");
    let mut empty_path = changed_fixture();
    empty_path.uncovered = vec![(String::new(), 1)];
    let _error33 = changed_line_coverage_event(&empty_path).expect_err("expected an error");
    let mut empty_uninstrumented = changed_fixture();
    empty_uninstrumented.uninstrumented = vec![String::new()];
    let _error34 =
        changed_line_coverage_event(&empty_uninstrumented).expect_err("expected an error");
    let mut unavailable = changed_fixture();
    unavailable.result = "unavailable".to_owned();
    unavailable.base.clear();
    unavailable.merge_base.clear();
    let _value35 = changed_line_coverage_event(&unavailable).expect("expected success");
}

#[test]
fn coverage_event_omits_an_absent_minimum_and_rejects_empty_names() {
    let mut coverage = coverage_fixture();
    coverage.minimum = None;
    let event = coverage_event(&coverage).expect("coverage");
    assert_eq!(event.get("minimum"), None, "{event}");
    coverage.cell.clear();
    let _error36 = coverage_event(&coverage).expect_err("expected an error");
    let mut blank_version = coverage_fixture();
    blank_version.dx_version.clear();
    let _error37 = coverage_event(&blank_version).expect_err("expected an error");
}
