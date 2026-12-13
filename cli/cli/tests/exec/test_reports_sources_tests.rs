use super::test_reports_shared_tests::{
    HALF_LCOV, MINIMAL_LCOV, PY_SOURCES, missing_uri, sources_completed, sources_set,
};
use super::test_support::{
    Harness, coverage_minimums, graph_rule, test_result_line, write_bep_artifact,
    write_manifest_sources,
};
use std::fs;

const ORPHAN_MANIFEST: &str = "v2 cell linux_x86_64\nprod source src/a.py\n";

const ORPHAN_MESSAGE: &str = "tracked source not owned by any Bazel target: src/orphan.py";

fn sources_harness(name: &str, manifest: &str, lcov: &str) -> Harness {
    let harness = Harness::new(name);
    write_manifest_sources(&harness, manifest);
    let lcov_uri = write_bep_artifact(&harness, "coverage.dat", lcov.as_bytes());
    let manifest_uri = write_bep_artifact(&harness, "sources.txt", manifest.as_bytes());
    Harness {
        raw_bep: Some(vec![
            sources_set("s1", &manifest_uri),
            sources_completed("//a:lib", true, "s1"),
            test_result_line("//a:t", &[(String::from("test.lcov"), lcov_uri)]),
        ]),
        ..harness
    }
}

#[test]
fn coverage_absent_production_source_is_a_notice() {
    let harness = sources_harness(
        "cov-sources-absent",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        MINIMAL_LCOV,
    );
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
            err.contains(
                "dx: coverage_sources_incomplete: production source absent from coverage report: src/b.py"
            ),
            "{err}"
        );
}

const OUT_OF_SCOPE_MANIFEST: &str =
    "v2 cell linux_x86_64\nprod source src/a.py\nprod source other/b.py\n";

const OUT_OF_SCOPE_MESSAGE: &str =
    "dx: coverage_sources_incomplete: production source absent from coverage report: other/b.py";

#[test]
fn coverage_scoped_run_ignores_unreported_sources_outside_the_scope() {
    let harness = sources_harness("cov-scope-outside", OUT_OF_SCOPE_MANIFEST, MINIMAL_LCOV);
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text", "//src:lib"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("coverage_sources_incomplete"), "{err}");
}

#[test]
fn coverage_scoped_run_flags_unreported_sources_inside_the_scope() {
    let harness = sources_harness(
        "cov-scope-inside",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        MINIMAL_LCOV,
    );
    let (code, _, err) = harness.run(&["coverage", "--output=text", "//src:lib"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains(
            "dx: coverage_sources_incomplete: production source absent from coverage report: src/b.py"
        ),
        "{err}"
    );
}

#[test]
fn coverage_full_run_flags_unreported_sources_anywhere() {
    let harness = sources_harness("cov-scope-full", OUT_OF_SCOPE_MANIFEST, MINIMAL_LCOV);
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text", "//..."]);
    assert_ne!(code, 0i32, "{err}");
    assert!(err.contains(OUT_OF_SCOPE_MESSAGE), "{err}");
}

#[test]
fn coverage_sources_report_lists_owned_and_absent() {
    let harness = sources_harness(
        "cov-sources-report",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\ntest source src/a_test.py\n",
        MINIMAL_LCOV,
    );
    let path = harness.workspace.join("sources.json");
    let (code, _, err) = harness.run(&[
        "coverage",
        "--output=text",
        &format!("--report=sources={}", path.display()),
    ]);
    assert_eq!(code, 0i32, "{err}");
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("sources report")).unwrap();
    assert_eq!(document["record_version"], serde_json::json!(2i32));
    assert_eq!(document["orphans"], serde_json::json!([]));
    assert_eq!(document["absent"], serde_json::json!(["src/b.py"]));
    assert_eq!(document["owned"]["src/a.py"], serde_json::json!("eligible"));
    assert_eq!(
        document["owned"]["src/a_test.py"],
        serde_json::json!("support")
    );
}

fn script_checkout(harness: &Harness) {
    fs::create_dir_all(harness.workspace.join("src")).expect("mkdir");
    fs::write(harness.workspace.join("src/BUILD.bazel"), "").expect("build");
    harness.query.script_checkout_git(0, "true\n");
    harness.query.script_checkout_git(0, "abc123\n");
    harness.query.script_checkout_git(0, "");
    harness.query.script_checkout_git(0, "true\n");
    harness
        .query
        .script_checkout_git(0, "src/a.py\0src/orphan.py\0src/BUILD.bazel\0");
    harness
        .query
        .script_graph(&[graph_rule("//src:lib", &["//src:a.py"], &[])]);
}

#[test]
fn coverage_tracked_orphan_fails_min_coverage() {
    let harness = sources_harness("cov-orphan-min", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains(ORPHAN_MESSAGE), "{err}");
}

#[test]
fn coverage_tracked_orphan_is_a_notice_without_minimum() {
    let harness = sources_harness("cov-orphan-notice", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    let path = harness.workspace.join("sources.json");
    let (code, _, err) = harness.run(&[
        "coverage",
        "--output=text",
        &format!("--report=sources={}", path.display()),
    ]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains(ORPHAN_MESSAGE), "{err}");
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("sources report")).unwrap();
    assert_eq!(document["orphans"], serde_json::json!(["src/orphan.py"]));
    assert_eq!(
        document["candidate"],
        serde_json::json!({"sha": "abc123", "dirty": false})
    );
}

#[test]
fn coverage_tracked_check_skips_scoped_runs() {
    let harness = sources_harness("cov-orphan-scoped", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text", "//src:lib"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains(ORPHAN_MESSAGE), "{err}");
}

#[test]
fn coverage_tracked_check_skips_non_git_workspace() {
    let harness = sources_harness("cov-orphan-nogit", ORPHAN_MANIFEST, MINIMAL_LCOV);
    harness.query.script_checkout_git(128, "");
    harness.query.script_checkout_git(128, "");
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains("dx: tracked sources unavailable: not a Git work tree"),
        "{err}"
    );
}

#[test]
fn coverage_tracked_query_failure_fails_min_coverage() {
    let harness = sources_harness("cov-orphan-query", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    harness.query.outputs.borrow_mut().clear();
    harness.query.script_failure(1, "ERROR: boom\n");
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("tracked sources unavailable:"), "{err}");
}

#[test]
fn coverage_event_carries_sha_dirty_and_collector() {
    let mut harness = sources_harness("cov-event-candidate", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    harness.raw_bep.as_mut().expect("bep").insert(
        0,
        r#"{"id":{"started":{}},"started":{"buildToolVersion":"9.0.0"}}"#.to_owned(),
    );
    let (code, out, err) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{err}");
    let event = out
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == "coverage")
        .expect("coverage event");
    assert_eq!(event["sha"], "abc123");
    assert_eq!(event["dirty"], false);
    assert_eq!(event["collector"], "bazel 9.0.0");
}

#[test]
fn coverage_zero_hit_line_fails_min_coverage() {
    let harness = sources_harness("cov-sources-zero-hit", PY_SOURCES, HALF_LCOV);
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("50.00% (1/2 lines) below minimum 100%"),
        "{err}"
    );
    assert!(err.contains("coverage_below_minimum"), "{err}");
}

#[test]
fn coverage_report_without_manifests_fails_min_coverage() {
    let harness = Harness::coverage("cov-sources-none", MINIMAL_LCOV.as_bytes());
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("coverage_below_minimum"), "{err}");
    assert!(
        err.contains("no coverage source manifests were reported"),
        "{err}"
    );
}

#[test]
fn coverage_event_reports_the_cell_account() {
    let harness = sources_harness(
        "cov-sources-event",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        MINIMAL_LCOV,
    );
    coverage_minimums(&harness, "min = 100");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events: Vec<serde_json::Value> = out
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let coverage: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| event["event"] == "coverage")
        .collect();
    assert_eq!(coverage.len(), 1, "{out}");
    let event = coverage[0];
    assert_eq!(event["cell"], "linux_x86_64", "{event}");
    assert_eq!(event["covered_lines"], 1i32, "{event}");
    assert_eq!(event["eligible_lines"], 1i32, "{event}");
    assert_eq!(event["minimum"], 100i32, "{event}");
    assert_eq!(event["result"], "fail", "{event}");
    assert_eq!(event["errors"], 1i32, "{event}");
    assert_eq!(event["dx_version"], dx_adopt::DX_VERSION, "{event}");
    assert!(
        events
            .iter()
            .any(|item| item["code"] == "coverage_below_minimum"),
        "{out}"
    );
}

#[test]
fn coverage_event_passes_a_clean_cell_without_minimum() {
    let harness = sources_harness("cov-sources-event-clean", PY_SOURCES, MINIMAL_LCOV);
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let event = out
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == "coverage")
        .unwrap_or_else(|| panic!("no coverage event: {out}"));
    assert_eq!(event["result"], "pass", "{event}");
    assert!(event.get("minimum").is_none(), "{event}");
}

#[test]
fn coverage_sources_counts_line_and_silent_test_sources() {
    let harness = sources_harness(
        "cov-sources-counts",
        "v2 cell linux_x86_64\nprod source src/a.py\ntest source src/a_test.py\n",
        MINIMAL_LCOV,
    );
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
            err.contains(
                "dx: coverage sources linux_x86_64: 1 raw, 0 excluded, 1 eligible, 1 covered lines; 1 eligible, 1 support, 0 excluded, 0 unsupported files"
            ),
            "{err}"
        );
    assert!(!err.contains("coverage_sources_incomplete"), "{err}");
}

#[test]
fn coverage_sources_counts_perl_sources() {
    let harness = sources_harness(
        "cov-sources-perl",
        "v2 cell linux_x86_64\nprod source src/a.pm\ntest source src/a_test.pl\n",
        "SF:src/a.pm\nDA:1,1\nend_of_record\n",
    );
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains(
            "1 eligible, 1 covered lines; 1 eligible, 1 support, 0 excluded, 0 unsupported files"
        ),
        "{err}"
    );
}

#[test]
fn coverage_sources_notice_is_a_json_event() {
    let harness = sources_harness(
        "cov-sources-json",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        MINIMAL_LCOV,
    );
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let notice = out
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["code"] == "coverage_sources_incomplete")
        .unwrap_or_else(|| panic!("no notice: {out}"));
    assert_eq!(notice["event"], "notice", "{notice}");
    assert_eq!(notice["severity"], "warning", "{notice}");
    assert_eq!(
        notice["message"],
        "production source absent from coverage report: src/b.py"
    );
    let counts = out
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["code"] == "coverage_sources")
        .unwrap_or_else(|| panic!("no counts notice: {out}"));
    assert_eq!(counts["severity"], "info", "{counts}");
    assert!(
        counts["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("coverage sources linux_x86_64: ")),
        "{counts}"
    );
}

#[test]
fn coverage_invalid_source_manifest_is_a_notice() {
    let harness = sources_harness("cov-sources-invalid", "v2 cell unknown\n", MINIMAL_LCOV);
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains("dx: coverage_sources_incomplete: invalid coverage source manifest"),
        "{err}"
    );
    assert!(err.contains("unknown cell"), "{err}");
}

#[test]
fn coverage_absent_production_source_fails_min_coverage() {
    let harness = sources_harness(
        "cov-sources-absent-gate",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        MINIMAL_LCOV,
    );
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(!err.contains("meets minimum"), "{err}");
    assert!(
            err.contains(
                "dx: coverage 100.00% (1/1 lines) in package linux_x86_64 has 1 coverage source gap (see"
            ),
            "{err}"
        );
    assert!(
            err.contains(
                "dx: coverage_sources_incomplete: production source absent from coverage report: src/b.py"
            ),
            "{err}"
        );
}

#[test]
fn coverage_unowned_report_path_fails_min_coverage() {
    let harness = sources_harness(
        "cov-sources-unowned-gate",
        "v2 cell linux_x86_64\nprod source src/other.py\n",
        "SF:src/a.py\nDA:1,1\nend_of_record\nSF:src/other.py\nDA:1,1\nend_of_record\n",
    );
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
            err.contains(
                "dx: coverage_sources_incomplete: coverage report path not owned by any target: src/a.py"
            ),
            "{err}"
        );
}

#[test]
fn coverage_invalid_source_manifest_fails_min_coverage() {
    let harness = sources_harness(
        "cov-sources-invalid-gate",
        "v2 cell unknown\n",
        MINIMAL_LCOV,
    );
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: coverage_sources_incomplete: invalid coverage source manifest"),
        "{err}"
    );
}

#[test]
fn coverage_sources_error_is_a_json_error_under_min_coverage() {
    let harness = sources_harness(
        "cov-sources-json-gate",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n",
        MINIMAL_LCOV,
    );
    coverage_minimums(&harness, "min = 100");
    let (code, out, _) = harness.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let error = out
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["code"] == "coverage_sources_incomplete")
        .unwrap_or_else(|| panic!("no error: {out}"));
    assert_eq!(error["event"], "error", "{error}");
    assert_eq!(
        error["message"],
        "production source absent from coverage report: src/b.py"
    );
}

#[test]
fn coverage_test_only_sources_pass_min_coverage() {
    let harness = sources_harness(
        "cov-sources-test-only-gate",
        "v2 cell linux_x86_64\nprod source src/a.py\ntest source src/a_test.py\n",
        MINIMAL_LCOV,
    );
    coverage_minimums(&harness, "min = 100");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("coverage_sources_incomplete"), "{err}");
}

#[test]
fn coverage_missing_source_manifest_blocks_min_coverage() {
    let harness = Harness::new("cov-sources-missing");
    let lcov_uri = write_bep_artifact(&harness, "coverage.dat", MINIMAL_LCOV.as_bytes());
    let harness_93 = Harness {
        raw_bep: Some(vec![
            sources_completed("//a:lib", false, "s1"),
            test_result_line("//a:t", &[(String::from("test.lcov"), lcov_uri)]),
        ]),
        ..harness
    };
    coverage_minimums(&harness_93, "min = 100");
    let (code, _, err) = harness_93.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("dx: incomplete_results: //a:lib did not report its coverage source manifest"),
        "{err}"
    );
    assert!(!err.contains("meets minimum"), "{err}");
}

#[test]
fn coverage_unreadable_source_manifest_is_incomplete() {
    let harness = Harness::new("cov-sources-unreadable");
    let lcov_uri = write_bep_artifact(&harness, "coverage.dat", MINIMAL_LCOV.as_bytes());
    let harness_92 = Harness {
        raw_bep: Some(vec![
            sources_set("s1", &missing_uri("sources.txt")),
            sources_completed("//a:lib", true, "s1"),
            test_result_line("//a:t", &[(String::from("test.lcov"), lcov_uri)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_92.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("coverage source manifests are unreadable"),
        "{err}"
    );
}
