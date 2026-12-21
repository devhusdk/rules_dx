use super::test_reports_shared_tests::{MINIMAL_LCOV, MINIMAL_TEST_XML};
use super::test_support::{
    Harness, event, events_of_kind, json_events, stderr_diagnostics, test_result_line,
    write_bep_artifact,
};
use std::fs;

#[test]
fn coverage_without_bazels_last_event_is_incomplete() {
    let mut harness = Harness::coverage("cov-unterminated", MINIMAL_LCOV.as_bytes());
    harness.unterminated_bep = true;
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: incomplete_results: build events ended before Bazel's last event"),
        "{err}"
    );
}

fn no_collector_configured(label: &str) -> String {
    serde_json::json!({
        "id": {"targetConfigured": {"label": label}},
        "configured": {
            "targetKind": "_zig_forward_test rule",
            "testSize": "SMALL",
            "tag": ["manual", "dx-no-coverage-collector"],
        },
    })
    .to_string()
}

#[test]
fn coverage_fails_when_only_collectorless_tests_ran() {
    let harness = Harness::new("cov-no-collector-only");
    let empty = write_bep_artifact(&harness, "zig.dat", b"");
    let harness_9 = Harness {
        raw_bep: Some(vec![
            no_collector_configured("//z:t"),
            test_result_line("//z:t", &[(String::from("coverage.dat"), empty)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_9.run(&["coverage", "--output=text", "--fail-on=warning"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: no_coverage_collector: no coverage collector for //z:t"),
        "{err}"
    );
    assert!(!err.contains("incomplete_results"), "{err}");
}

#[test]
fn coverage_fails_when_collectorless_tests_mix_with_lcov() {
    let harness = Harness::new("cov-no-collector-mixed");
    let empty = write_bep_artifact(&harness, "zig2.dat", b"");
    let ok = write_bep_artifact(&harness, "rust.dat", MINIMAL_LCOV.as_bytes());
    let harness_8 = Harness {
        raw_bep: Some(vec![
            no_collector_configured("//z:t"),
            test_result_line("//z:t", &[(String::from("coverage.dat"), empty.clone())]),
            test_result_line("//z:t", &[(String::from("coverage.dat"), empty)]),
            test_result_line("//r:t", &[(String::from("coverage.dat"), ok)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_8.run(&[
        "coverage",
        "--output=text",
        "--fail-on=warning",
        "--report=lcov=out.lcov",
    ]);
    assert_eq!(code, 1i32, "{err}");
    let collectorless: Vec<(&str, &str)> = stderr_diagnostics(&err)
        .into_iter()
        .filter(|(diagnostic, _)| *diagnostic == "no_coverage_collector")
        .collect();
    assert_eq!(
        collectorless,
        [("no_coverage_collector", "no coverage collector for //z:t")],
        "{err}"
    );
    let document = fs::read(harness_8.workspace.join("out.lcov")).expect("lcov");
    assert_eq!(document, MINIMAL_LCOV.as_bytes());
}

#[test]
fn coverage_skips_collectorless_tests_with_one_line_per_language() {
    let harness = Harness::new("cov-no-collector-skip");
    let empty = write_bep_artifact(&harness, "zig4.dat", b"");
    let ok = write_bep_artifact(&harness, "rust2.dat", MINIMAL_LCOV.as_bytes());
    let harness_7 = Harness {
        raw_bep: Some(vec![
            no_collector_configured("//z:a"),
            no_collector_configured("//z:b"),
            test_result_line("//z:a", &[(String::from("coverage.dat"), empty.clone())]),
            test_result_line("//z:b", &[(String::from("coverage.dat"), empty)]),
            test_result_line("//r:t", &[(String::from("coverage.dat"), ok)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_7.run(&["coverage", "--output=text", "--fail-on=error"]);
    assert_eq!(code, 0i32, "{err}");
    assert_eq!(
        err.matches("dx: skipped 2 zig tests: no coverage collector (#7298)")
            .count(),
        1,
        "{err}"
    );
    assert!(!err.contains("dx: no_coverage_collector"), "{err}");
}

#[test]
fn coverage_ignores_collectorless_tests_without_results() {
    let mut harness = Harness::coverage("cov-no-collector-filtered", MINIMAL_LCOV.as_bytes());
    let mut lines = vec![no_collector_configured("//z:skipped")];
    lines.extend(harness.raw_bep.take().expect("bep"));
    harness.raw_bep = Some(lines);
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("no_coverage_collector"), "{err}");
}

#[test]
fn coverage_no_collector_is_a_json_error_event() {
    let harness = Harness::new("cov-no-collector-json");
    let empty = write_bep_artifact(&harness, "zig3.dat", b"");
    let harness_6 = Harness {
        raw_bep: Some(vec![
            no_collector_configured("//z:t"),
            test_result_line("//z:t", &[(String::from("coverage.dat"), empty)]),
        ]),
        ..harness
    };
    let (code, out, _) = harness_6.run(&["coverage", "--output=json", "--fail-on=warning"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "error")
            .iter()
            .any(|event| event["code"] == serde_json::json!("no_coverage_collector")),
        "{out}"
    );
    assert_eq!(
        event(&events, "command_finished")["results_complete"],
        serde_json::json!(true),
        "{out}"
    );
}

#[test]
fn coverage_reports_kcov_lcov_from_untagged_zig_tests() {
    let harness = Harness::new("cov-zig-kcov");
    let kcov = "SF:zig/calc.zig\nDA:1,2\nDA:6,0\nLF:2\nLH:1\nend_of_record\n";
    let uri = write_bep_artifact(&harness, "kcov.dat", kcov.as_bytes());
    let configured = serde_json::json!({
        "id": {"targetConfigured": {"label": "//z:t"}},
        "configured": {"targetKind": "_zig_forward_test rule", "testSize": "SMALL", "tag": []},
    })
    .to_string();
    let harness_5 = Harness {
        raw_bep: Some(vec![
            configured,
            test_result_line("//z:t", &[(String::from("coverage.dat"), uri)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_5.run(&[
        "coverage",
        "--output=text",
        "--fail-on=warning",
        "--report=lcov=out.lcov",
    ]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("no coverage collector"), "{err}");
    let document = fs::read(harness_5.workspace.join("out.lcov")).expect("lcov");
    assert_eq!(document, kcov.as_bytes());
}

#[test]
fn coverage_reports_kcov_lcov_from_untagged_fortran_tests() {
    let harness = Harness::new("cov-fortran-kcov");
    let kcov = "SF:fortran/calc.f90\nDA:1,2\nDA:6,0\nLF:2\nLH:1\nend_of_record\n";
    let uri = write_bep_artifact(&harness, "kcov.dat", kcov.as_bytes());
    let configured = serde_json::json!({
        "id": {"targetConfigured": {"label": "//f:t"}},
        "configured": {"targetKind": "_fortran_forward_test rule", "testSize": "SMALL", "tag": []},
    })
    .to_string();
    let harness_4 = Harness {
        raw_bep: Some(vec![
            configured,
            test_result_line("//f:t", &[(String::from("coverage.dat"), uri)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_4.run(&[
        "coverage",
        "--output=text",
        "--fail-on=warning",
        "--report=lcov=out.lcov",
    ]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("no coverage collector"), "{err}");
    let document = fs::read(harness_4.workspace.join("out.lcov")).expect("lcov");
    assert_eq!(document, kcov.as_bytes());
}

#[test]
fn coverage_reports_bisect_lcov_from_untagged_ocaml_tests() {
    let harness = Harness::new("cov-ocaml-bisect");
    let lcov = "SF:ocaml/calc.ml\nDA:1,2\nDA:6,0\nLF:2\nLH:1\nend_of_record\n";
    let uri = write_bep_artifact(&harness, "bisect.dat", lcov.as_bytes());
    let configured = serde_json::json!({
        "id": {"targetConfigured": {"label": "//o:t"}},
        "configured": {"targetKind": "_ocaml_forward_test rule", "testSize": "SMALL", "tag": []},
    })
    .to_string();
    let harness_3 = Harness {
        raw_bep: Some(vec![
            configured,
            test_result_line("//o:t", &[(String::from("coverage.dat"), uri)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_3.run(&[
        "coverage",
        "--output=text",
        "--fail-on=warning",
        "--report=lcov=out.lcov",
    ]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("no coverage collector"), "{err}");
    let document = fs::read(harness_3.workspace.join("out.lcov")).expect("lcov");
    assert_eq!(document, lcov.as_bytes());
}

#[test]
fn ignores_the_no_collector_tag() {
    let harness = Harness::new("test-no-collector");
    let uri = write_bep_artifact(&harness, "zig.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_2 = Harness {
        raw_bep: Some(vec![
            no_collector_configured("//z:t"),
            test_result_line("//z:t", &[(String::from("test.xml"), uri)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_2.run(&["test", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("no_coverage_collector"), "{err}");
}
