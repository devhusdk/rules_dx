use super::test_reports_shared_tests::{
    EvidenceRun, HALF_LCOV, MINIMAL_LCOV, PY_SOURCES, coverage_run, missing_uri, verdict,
};
use super::test_support::{
    Harness, coverage_minimums, graph_rule, sources_completed, sources_set, test_result_line,
    write_bep_artifact, write_manifest_sources,
};
use std::fs;

const INCOMPLETE: &str = "coverage_sources_incomplete";

const BELOW_MINIMUM: &str = "coverage_below_minimum";

const NO_MANIFESTS: &str = "no coverage source manifests were reported";

const ORPHAN_MANIFEST: &str = "v2 cell linux_x86_64\nprod source src/a.py\n";

const ORPHAN_MESSAGE: &str = "tracked source not owned by any Bazel target: src/orphan.py";

const ABSENT_MANIFEST: &str = "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\n";

const ABSENT_MESSAGE: &str = "production source absent from coverage report: src/b.py";

const OUT_OF_SCOPE_MANIFEST: &str =
    "v2 cell linux_x86_64\nprod source src/a.py\nprod source other/b.py\n";

const TEST_ONLY_MANIFEST: &str =
    "v2 cell linux_x86_64\nprod source src/a.py\ntest source src/a_test.py\n";

const COUNT_KEYS: [&str; 8] = [
    "raw_lines",
    "excluded_lines",
    "eligible_lines",
    "covered_lines",
    "eligible_files",
    "support_files",
    "excluded_files",
    "unsupported_files",
];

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

fn counts(run: &EvidenceRun) -> Vec<(&'static str, u64)> {
    let event = run
        .out
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["event"] == "coverage")
        .unwrap_or_else(|| panic!("no coverage event: {}", run.out));
    COUNT_KEYS
        .iter()
        .map(|key| (*key, event[*key].as_u64().unwrap_or_default()))
        .collect()
}

fn owned(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|code| (*code).to_owned()).collect()
}

struct SourcesCase {
    name: &'static str,
    manifest: &'static str,
    lcov: &'static str,
    minimum: bool,
    scope: &'static [&'static str],
    code: i32,
    errors: &'static [&'static str],
    incomplete: &'static [(&'static str, &'static str)],
}

#[test]
fn coverage_flags_owned_sources_the_report_misses_within_the_run_scope() {
    let cases = [
        SourcesCase {
            name: "cov-sources-absent",
            manifest: ABSENT_MANIFEST,
            lcov: MINIMAL_LCOV,
            minimum: false,
            scope: &[],
            code: 0,
            errors: &[],
            incomplete: &[("warning", ABSENT_MESSAGE)],
        },
        SourcesCase {
            name: "cov-sources-absent-gate",
            manifest: ABSENT_MANIFEST,
            lcov: MINIMAL_LCOV,
            minimum: true,
            scope: &[],
            code: 1,
            errors: &[BELOW_MINIMUM, INCOMPLETE],
            incomplete: &[("error", ABSENT_MESSAGE)],
        },
        SourcesCase {
            name: "cov-scope-outside",
            manifest: OUT_OF_SCOPE_MANIFEST,
            lcov: MINIMAL_LCOV,
            minimum: true,
            scope: &["//src:lib"],
            code: 0,
            errors: &[],
            incomplete: &[],
        },
        SourcesCase {
            name: "cov-scope-inside",
            manifest: ABSENT_MANIFEST,
            lcov: MINIMAL_LCOV,
            minimum: false,
            scope: &["//src:lib"],
            code: 0,
            errors: &[],
            incomplete: &[("warning", ABSENT_MESSAGE)],
        },
        SourcesCase {
            name: "cov-scope-full",
            manifest: OUT_OF_SCOPE_MANIFEST,
            lcov: MINIMAL_LCOV,
            minimum: true,
            scope: &["//..."],
            code: 1,
            errors: &[BELOW_MINIMUM, INCOMPLETE],
            incomplete: &[(
                "error",
                "production source absent from coverage report: other/b.py",
            )],
        },
        SourcesCase {
            name: "cov-sources-test-only-gate",
            manifest: TEST_ONLY_MANIFEST,
            lcov: MINIMAL_LCOV,
            minimum: true,
            scope: &[],
            code: 0,
            errors: &[],
            incomplete: &[],
        },
        SourcesCase {
            name: "cov-sources-unowned-gate",
            manifest: "v2 cell linux_x86_64\nprod source src/other.py\n",
            lcov: "SF:src/a.py\nDA:1,1\nend_of_record\nSF:src/other.py\nDA:1,1\nend_of_record\n",
            minimum: true,
            scope: &[],
            code: 1,
            errors: &[BELOW_MINIMUM, INCOMPLETE],
            incomplete: &[(
                "error",
                "coverage report path not owned by any target: src/a.py",
            )],
        },
    ];
    for case in cases {
        let harness = sources_harness(case.name, case.manifest, case.lcov);
        if case.minimum {
            coverage_minimums(&harness, "coverage_min = 100");
        }
        let run = coverage_run(&harness, case.scope);
        assert_eq!(
            (run.code, run.errors.clone(), run.problems_coded(INCOMPLETE)),
            (case.code, owned(case.errors), case.incomplete.to_vec()),
            "{}: {}",
            case.name,
            run.out
        );
    }
}

#[test]
fn coverage_invalid_source_manifest_is_a_notice_and_fails_min_coverage() {
    let manifest = "v2 cell unknown\n";
    let parse_error = dx_lcov::parse_source_manifest(manifest).expect_err("unknown cell");
    let invalid = format!("invalid coverage source manifest sources.txt: {parse_error}");
    let gaps = [
        invalid.as_str(),
        NO_MANIFESTS,
        "coverage report path not owned by any target: src/a.py",
    ];
    for (name, minimum, code, kind) in [
        ("cov-sources-invalid", false, 0, "warning"),
        ("cov-sources-invalid-gate", true, 1, "error"),
    ] {
        let harness = sources_harness(name, manifest, MINIMAL_LCOV);
        if minimum {
            coverage_minimums(&harness, "coverage_min = 100");
        }
        let run = coverage_run(&harness, &[]);
        assert_eq!(
            (run.code, run.problems_coded(INCOMPLETE)),
            (code, gaps.iter().map(|gap| (kind, *gap)).collect()),
            "{name}: {}",
            run.out
        );
    }
}

#[test]
fn coverage_invalid_source_manifest_fails_the_changed_line_minimum() {
    let harness = sources_harness("cov-invalid-changed", "v2 cell unknown\n", MINIMAL_LCOV);
    coverage_minimums(&harness, "coverage_min_changed_lines = 90");
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (
            run.code,
            run.problems_coded("changed_line_coverage_incomplete").len()
        ),
        (1, 1),
        "{}",
        run.out
    );
}

#[test]
fn coverage_sources_report_lists_owned_and_absent() {
    let harness = sources_harness(
        "cov-sources-report",
        "v2 cell linux_x86_64\nprod source src/a.py\nprod source src/b.py\ntest source src/a_test.py\n",
        MINIMAL_LCOV,
    );
    let path = harness.workspace.join("sources.json");
    let run = coverage_run(&harness, &[&format!("--report=sources={}", path.display())]);
    assert_eq!(run.code, 0i32, "{}", run.out);
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("sources report")).unwrap();
    assert_eq!(document["record_version"], serde_json::json!(3i32));
    assert_eq!(document["minimum"], serde_json::Value::Null);
    assert_eq!(document["covered_lines"], serde_json::json!(1i32));
    assert_eq!(document["eligible_lines"], serde_json::json!(1i32));
    assert_eq!(
        document["lines"],
        serde_json::json!({"src/a.py": [1i32, 1i32]})
    );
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
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (run.code, run.problems_coded(INCOMPLETE)),
        (1, vec![("error", ORPHAN_MESSAGE)]),
        "{}",
        run.out
    );
}

#[test]
fn coverage_tracked_orphan_is_a_notice_without_minimum() {
    let harness = sources_harness("cov-orphan-notice", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    let path = harness.workspace.join("sources.json");
    let run = coverage_run(&harness, &[&format!("--report=sources={}", path.display())]);
    assert_eq!(
        (run.code, run.problems_coded(INCOMPLETE)),
        (0, vec![("warning", ORPHAN_MESSAGE)]),
        "{}",
        run.out
    );
    let document: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("sources report")).unwrap();
    assert_eq!(document["orphans"], serde_json::json!(["src/orphan.py"]));
    assert_eq!(
        document["candidate"],
        serde_json::json!({"sha": "abc123", "dirty": false})
    );
}

#[test]
fn coverage_needs_no_manifest_of_a_testonly_support_target() {
    let message = "//b:lib did not report its coverage source manifest";
    for (support, code) in [("//c:lib\n", 1i32), ("//b:lib\n", 0)] {
        let mut harness = sources_harness("cov-support-manifest", ORPHAN_MANIFEST, MINIMAL_LCOV);
        coverage_minimums(&harness, "coverage_min = 100");
        harness.query.script_test_support(support);
        if let Some(bep) = harness.raw_bep.as_mut() {
            bep.push(sources_completed("//b:lib", false, "s1"));
        }
        let run = coverage_run(&harness, &[]);
        assert_eq!(
            (run.code, run.out.contains(message)),
            (code, code == 1i32),
            "{support}: {}",
            run.out
        );
    }
}

#[test]
fn coverage_keeps_the_manifests_of_a_run_whose_build_failed() {
    let mut harness = sources_harness("cov-build-failed", PY_SOURCES, HALF_LCOV);
    harness.bazel_code = 1;
    if let Some(bep) = harness.raw_bep.as_mut() {
        bep.push(sources_completed("//b:lib", false, "s1"));
    }
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (
            run.code,
            run.verdicts.clone(),
            run.problems_coded(INCOMPLETE)
        ),
        (1, vec![verdict("pass", 1, 2, None)], vec![]),
        "{}",
        run.out
    );
}

#[test]
fn coverage_tracked_check_skips_scoped_runs() {
    let harness = sources_harness("cov-orphan-scoped", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &["//src:lib"]);
    assert_eq!(
        (run.code, run.problems_coded(INCOMPLETE)),
        (0, vec![]),
        "{}",
        run.out
    );
}

#[test]
fn coverage_tracked_check_skips_non_git_workspace() {
    let harness = sources_harness("cov-orphan-nogit", ORPHAN_MANIFEST, MINIMAL_LCOV);
    harness.query.script_checkout_git(0, "false\n");
    harness.query.script_checkout_git(0, "false\n");
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (run.code, run.problems_coded("coverage_sources")),
        (
            0,
            vec![(
                "warning",
                "tracked sources unavailable: not a Git work tree"
            )]
        ),
        "{}",
        run.out
    );
}

#[test]
fn coverage_tracked_query_failure_fails_min_coverage() {
    let harness = sources_harness("cov-orphan-query", ORPHAN_MANIFEST, MINIMAL_LCOV);
    script_checkout(&harness);
    harness.query.outputs.borrow_mut().clear();
    harness.query.script_failure(1, "ERROR: boom\n");
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &[]);
    let kinds: Vec<&str> = run
        .problems_coded(INCOMPLETE)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!((run.code, kinds), (1, vec!["error"]), "{}", run.out);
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
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (run.code, run.errors, run.verdicts),
        (
            1,
            owned(&[BELOW_MINIMUM]),
            vec![verdict("fail", 1, 2, Some(100))]
        ),
        "{}",
        run.out
    );
}

#[test]
fn coverage_report_without_manifests_fails_min_coverage() {
    let harness = Harness::coverage("cov-sources-none", MINIMAL_LCOV.as_bytes());
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (run.code, run.problems_coded(INCOMPLETE)),
        (
            1,
            vec![
                ("error", NO_MANIFESTS),
                (
                    "error",
                    "coverage report path not owned by any target: src/a.py"
                ),
            ]
        ),
        "{}",
        run.out
    );
    assert!(
        run.errors.iter().any(|code| code == BELOW_MINIMUM),
        "{}",
        run.out
    );
}

#[test]
fn coverage_event_reports_the_cell_account() {
    let harness = sources_harness("cov-sources-event", ABSENT_MANIFEST, MINIMAL_LCOV);
    coverage_minimums(&harness, "coverage_min = 100");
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
    let [event] = coverage.as_slice() else {
        panic!("one coverage event: {out}");
    };
    assert_eq!(event["cell"], "linux_x86_64", "{event}");
    assert_eq!(event["covered_lines"], 1i32, "{event}");
    assert_eq!(event["eligible_lines"], 1i32, "{event}");
    assert_eq!(event["minimum"], 100i32, "{event}");
    assert_eq!(event["status"], "fail", "{event}");
    assert_eq!(event["errors"], 1i32, "{event}");
    assert_eq!(event["dx_version"], dx_adopt::DX_VERSION, "{event}");
    assert!(
        events.iter().any(|item| item["code"] == BELOW_MINIMUM),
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
    assert_eq!(event["status"], "pass", "{event}");
    assert!(event.get("minimum").is_none(), "{event}");
}

#[test]
fn coverage_sources_count_lines_and_files_per_language() {
    let cases = [
        ("cov-sources-counts", TEST_ONLY_MANIFEST, MINIMAL_LCOV),
        (
            "cov-sources-perl",
            "v2 cell linux_x86_64\nprod source src/a.pm\ntest source src/a_test.pl\n",
            "SF:src/a.pm\nDA:1,1\nend_of_record\n",
        ),
    ];
    for (name, manifest, lcov) in cases {
        let harness = sources_harness(name, manifest, lcov);
        let run = coverage_run(&harness, &[]);
        assert_eq!(
            (run.code, run.problems_coded(INCOMPLETE), counts(&run)),
            (
                0,
                vec![],
                vec![
                    ("raw_lines", 1),
                    ("excluded_lines", 0),
                    ("eligible_lines", 1),
                    ("covered_lines", 1),
                    ("eligible_files", 1),
                    ("support_files", 1),
                    ("excluded_files", 0),
                    ("unsupported_files", 0),
                ]
            ),
            "{name}: {}",
            run.out
        );
    }
}

#[test]
fn coverage_missing_source_manifest_blocks_min_coverage() {
    let harness = Harness::new("cov-sources-missing");
    let lcov_uri = write_bep_artifact(&harness, "coverage.dat", MINIMAL_LCOV.as_bytes());
    let harness = Harness {
        raw_bep: Some(vec![
            sources_completed("//a:lib", false, "s1"),
            test_result_line("//a:t", &[(String::from("test.lcov"), lcov_uri)]),
        ]),
        ..harness
    };
    coverage_minimums(&harness, "coverage_min = 100");
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (run.code, run.problems_coded("incomplete_results")),
        (
            1,
            vec![(
                "error",
                "//a:lib did not report its coverage source manifest"
            )]
        ),
        "{}",
        run.out
    );
    assert!(
        run.verdicts.iter().all(|(result, ..)| result != "pass"),
        "{}",
        run.out
    );
}

#[test]
fn coverage_unreadable_source_manifest_is_incomplete() {
    let harness = Harness::new("cov-sources-unreadable");
    let lcov_uri = write_bep_artifact(&harness, "coverage.dat", MINIMAL_LCOV.as_bytes());
    let harness = Harness {
        raw_bep: Some(vec![
            sources_set("s1", &missing_uri("sources.txt")),
            sources_completed("//a:lib", true, "s1"),
            test_result_line("//a:t", &[(String::from("test.lcov"), lcov_uri)]),
        ]),
        ..harness
    };
    let run = coverage_run(&harness, &[]);
    assert_eq!(
        (run.code, run.errors),
        (1, owned(&["incomplete_results"])),
        "{}",
        run.out
    );
}
