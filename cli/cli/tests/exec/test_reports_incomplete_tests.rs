use super::test_reports_shared_tests::{MINIMAL_LCOV, MINIMAL_TEST_XML, missing_uri, owning_a};
use super::test_support::{
    Harness, coverage_minimums, event_codes, finished_event, json_events,
    test_result_identity_line, test_result_line, write_bep_artifact,
};
use std::fs;

#[test]
fn coverage_ignores_non_lcov_and_reports_missing() {
    let harness = Harness::new("cov-ignore");
    let xml = write_bep_artifact(&harness, "x.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_83 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), xml)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_83.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("no coverage.dat"), "{err}");
}

#[test]
fn coverage_report_without_lcov_names_the_gap_not_the_destination() {
    let harness = Harness::new("cov-gap-report");
    let xml = write_bep_artifact(&harness, "x.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_82 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), xml)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_82.run(&["coverage", "--output=text", "--report=lcov=out.lcov"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");
    assert!(err.contains("no coverage.dat"), "{err}");
    assert!(err.contains("fix the test or coverage problem"), "{err}");
    assert!(!err.contains("writable"), "{err}");
}

#[test]
fn coverage_unreadable_is_incomplete() {
    let harness = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("coverage.dat"), missing_uri("c.dat"))],
        )]),
        ..Harness::new("cov-unreadable")
    };
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
}

#[test]
fn coverage_single_missing_dat_fails_when_bazel_passed() {
    let harness = Harness::new("cov-partial-missing");
    let raw = (0i32..4i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("coverage.dat"),
                    write_bep_artifact(
                        &harness,
                        &format!("ok7-{index}.dat"),
                        MINIMAL_LCOV.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    lines.push(test_result_line(
        "//a:missing",
        &[(String::from("coverage.dat"), missing_uri("missing.dat"))],
    ));
    let harness_81 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_81.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(
        err.contains("coverage.dat for //a:missing (run 1, shard 1, attempt 1)"),
        "{err}"
    );
}

#[test]
fn coverage_missing_artifact_blocks_min_coverage() {
    let harness = Harness::new("cov-missing-threshold");
    let raw = (0i32..4i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("coverage.dat"),
                    write_bep_artifact(
                        &harness,
                        &format!("ok8-{index}.dat"),
                        MINIMAL_LCOV.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    lines.push(test_result_line(
        "//a:missing",
        &[(String::from("coverage.dat"), missing_uri("missing.dat"))],
    ));
    let harness_80 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    coverage_minimums(&harness_80, "min = 100");
    let (code, _, err) = harness_80.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(!err.contains("meets minimum"), "{err}");
}

#[test]
fn coverage_invalid_artifact_blocks_min_coverage() {
    let harness = Harness::new("cov-invalid-threshold");
    let ok_uri = write_bep_artifact(&harness, "ok.dat", MINIMAL_LCOV.as_bytes());
    let bad_uri = write_bep_artifact(&harness, "bad.dat", b"not lcov");
    let harness_79 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:ok", &[(String::from("coverage.dat"), ok_uri)]),
            test_result_line("//a:bad", &[(String::from("coverage.dat"), bad_uri)]),
        ]),
        ..harness
    };
    coverage_minimums(&harness_79, "min = 100");
    let (code, _, err) = harness_79.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(
        err.contains("invalid coverage.dat for //a:bad (run 1, shard 1, attempt 1)"),
        "{err}"
    );
    assert!(!err.contains("meets minimum"), "{err}");
}

#[test]
fn coverage_superseded_attempt_is_not_required() {
    let harness = Harness::new("cov-retry-ok");
    let final_uri = write_bep_artifact(&harness, "final.dat", MINIMAL_LCOV.as_bytes());
    let harness_78 = Harness {
        raw_bep: Some(vec![
            test_result_identity_line(
                "//a:t",
                1,
                1,
                1,
                &[(String::from("test.lcov"), missing_uri("attempt1.dat"))],
            ),
            test_result_identity_line("//a:t", 1, 1, 2, &[(String::from("test.lcov"), final_uri)]),
        ]),
        ..harness
    };
    let harness_77 = owning_a(harness_78);
    coverage_minimums(&harness_77, "min = 100");
    let (code, _, err) = harness_77.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("incomplete_results"), "{err}");
    assert!(err.contains("meets minimum 100%"), "{err}");
}

#[test]
fn coverage_final_attempt_missing_is_required() {
    let harness = Harness::new("cov-retry-missing");
    let stale_uri = write_bep_artifact(&harness, "stale.dat", MINIMAL_LCOV.as_bytes());
    let harness_76 = Harness {
        raw_bep: Some(vec![
            test_result_identity_line("//a:t", 1, 1, 1, &[(String::from("test.lcov"), stale_uri)]),
            test_result_identity_line(
                "//a:t",
                1,
                1,
                2,
                &[(String::from("test.lcov"), missing_uri("final.dat"))],
            ),
        ]),
        ..harness
    };
    let (code, _, err) = harness_76.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(
        err.contains("test.lcov for //a:t (run 1, shard 1, attempt 2)"),
        "{err}"
    );
}

#[test]
fn coverage_uninstrumented_test_does_not_demand_coverage() {
    let harness = Harness::new("cov-uninstrumented");
    let lcov_uri = write_bep_artifact(&harness, "inst.dat", MINIMAL_LCOV.as_bytes());
    let xml_uri = write_bep_artifact(&harness, "plain.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_75 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:instrumented", &[(String::from("test.lcov"), lcov_uri)]),
            test_result_line("//a:plain", &[(String::from("test.xml"), xml_uri)]),
        ]),
        ..harness
    };
    let harness_74 = owning_a(harness_75);
    coverage_minimums(&harness_74, "min = 100");
    let (code, _, err) = harness_74.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("incomplete_results"), "{err}");
    assert!(err.contains("meets minimum 100%"), "{err}");
}

#[test]
fn coverage_partial_report_is_written_and_marked_incomplete() {
    let harness = Harness::new("cov-partial-report");
    let ok_uri = write_bep_artifact(&harness, "ok.dat", MINIMAL_LCOV.as_bytes());
    let harness_73 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:ok", &[(String::from("coverage.dat"), ok_uri)]),
            test_result_line(
                "//a:missing",
                &[(String::from("coverage.dat"), missing_uri("missing.dat"))],
            ),
        ]),
        ..harness
    };
    let (code, out, err) = harness_73.run(&["coverage", "--output=text", "--report=lcov=out.lcov"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(out.contains("Wrote lcov report to out.lcov."), "{out}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(
        err.contains("coverage.dat for //a:missing"),
        "the partial report names the missing target artifact: {err}"
    );
    let document = fs::read(harness_73.workspace.join("out.lcov")).expect("lcov");
    assert_eq!(document, MINIMAL_LCOV.as_bytes());
}

#[test]
fn coverage_incomplete_json_agrees_with_exit_status() {
    let harness = Harness::new("cov-incomplete-json");
    let ok_uri = write_bep_artifact(&harness, "ok.dat", MINIMAL_LCOV.as_bytes());
    let harness_72 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:ok", &[(String::from("coverage.dat"), ok_uri)]),
            test_result_line(
                "//a:missing",
                &[(String::from("coverage.dat"), missing_uri("missing.dat"))],
            ),
        ]),
        ..harness
    };
    coverage_minimums(&harness_72, "min = 100");
    let (code, out, _) = harness_72.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let codes = event_codes(&events);
    assert!(codes.contains(&"incomplete_results"), "{out}");
    assert!(!codes.contains(&"coverage_below_minimum"), "{out}");
    assert_eq!(finished_event(&events)["results_complete"], false, "{out}");
}

#[test]
fn coverage_two_missing_dats_fail_when_bazel_passed() {
    let harness = Harness::new("cov-partial-two");
    let raw = (0i32..6i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("coverage.dat"),
                    write_bep_artifact(
                        &harness,
                        &format!("ok3-{index}.dat"),
                        MINIMAL_LCOV.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    for index in 0i32..2i32 {
        lines.push(test_result_line(
            &format!("//a:missing{index}"),
            &[(
                String::from("coverage.dat"),
                missing_uri(&format!("missing3-{index}.dat")),
            )],
        ));
    }
    let harness_71 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_71.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(err.contains("2 missing or invalid results"), "{err}");
}

#[test]
fn coverage_one_invalid_and_one_missing_dat_fail_when_bazel_passed() {
    let harness = Harness::new("cov-mixed-two");
    let raw = (0i32..6i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("test.lcov"),
                    write_bep_artifact(
                        &harness,
                        &format!("ok4-{index}.dat"),
                        MINIMAL_LCOV.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    lines.push(test_result_line(
        "//a:bad",
        &[(
            String::from("test.lcov"),
            write_bep_artifact(&harness, "bad3.dat", b"not lcov"),
        )],
    ));
    lines.push(test_result_line(
        "//a:missing",
        &[(String::from("coverage.dat"), missing_uri("missing5.dat"))],
    ));
    let harness_70 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_70.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(err.contains("2 missing or invalid results"), "{err}");
}

#[test]
fn coverage_large_missing_fraction_fails_when_bazel_passed() {
    let harness = Harness::new("cov-partial-majority");
    let raw = (0i32..2i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("coverage.dat"),
                    write_bep_artifact(
                        &harness,
                        &format!("ok6-{index}.dat"),
                        MINIMAL_LCOV.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    for index in 0i32..5i32 {
        lines.push(test_result_line(
            &format!("//a:missing{index}"),
            &[(
                String::from("coverage.dat"),
                missing_uri(&format!("covmajority{index}.dat")),
            )],
        ));
    }
    let harness_69 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_69.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("5 missing or invalid results"), "{err}");
}

#[test]
fn coverage_empty_dat_does_not_count_as_missing() {
    let harness = Harness::new("cov-empty-ok");
    let empty = write_bep_artifact(&harness, "empty2.dat", b"");
    let ok = write_bep_artifact(&harness, "ok5.dat", MINIMAL_LCOV.as_bytes());
    let harness_68 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:empty", &[(String::from("coverage.dat"), empty)]),
            test_result_line("//a:ok", &[(String::from("coverage.dat"), ok)]),
        ]),
        ..harness
    };
    let (code, _, err) = harness_68.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(!err.contains("incomplete_results"), "{err}");
}

#[test]
fn coverage_single_missing_dat_fails_when_bazel_failed() {
    let harness = Harness::new("cov-partial-bazelfail");
    let uri = write_bep_artifact(&harness, "ok2.dat", MINIMAL_LCOV.as_bytes());
    let harness_67 = Harness {
        bazel_code: 1,
        raw_bep: Some(vec![
            test_result_line("//a:ok", &[(String::from("coverage.dat"), uri)]),
            test_result_line(
                "//a:missing",
                &[(String::from("coverage.dat"), missing_uri("missing2.dat"))],
            ),
        ]),
        ..harness
    };
    let (code, _, err) = harness_67.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
}

#[test]
fn coverage_report_failed_when_incomplete() {
    let harness = Harness::new("cov-repfail");
    let uri = write_bep_artifact(&harness, "bad2.dat", b"not lcov");
    let harness_66 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_66.run(&["coverage", "--output=text", "--report=lcov=out.lcov"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");
}
