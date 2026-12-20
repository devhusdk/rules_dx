use super::test_reports_shared_tests::{
    MINIMAL_LCOV, MINIMAL_TEST_XML, coverage_run, gap, missing_targets, missing_uri, owning_a,
    verdict,
};
use super::test_support::{
    Harness, coverage_minimums, finished_event, json_events, test_result_identity_line,
    test_result_line, write_bep_artifact,
};
use dx_exec_core::guidance::EVIDENCE_GAP_NEXT;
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
    let run = coverage_run(&harness_83, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [], "no per-target artifact was claimed");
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
    let run = coverage_run(&harness_82, &["--report=lcov=out.lcov"]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(
        run.errors,
        ["report_failed", "incomplete_results"],
        "{}",
        run.out
    );
    let (_, _, err) = harness_82.run(&["coverage", "--output=text", "--report=lcov=out.lcov"]);
    assert!(
        err.lines().any(|line| line == EVIDENCE_GAP_NEXT),
        "the next step names the evidence gap, not the destination: {err}"
    );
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
    let run = coverage_run(&harness, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [gap("//a:t", 1, "missing")]);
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
    let run = coverage_run(&harness_81, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [gap("//a:missing", 1, "missing")]);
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
    let run = coverage_run(&harness_80, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.verdicts, [], "no verdict on incomplete evidence");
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
    let run = coverage_run(&harness_79, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [gap("//a:bad", 1, "invalid")]);
    assert_eq!(run.verdicts, [], "no verdict on incomplete evidence");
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
    let run = coverage_run(&harness_77, &[]);
    assert_eq!(run.code, 0i32, "{}", run.out);
    assert_eq!(run.errors, Vec::<String>::new(), "{}", run.out);
    assert_eq!(run.verdicts, [verdict("pass", 1, 1, Some(100))]);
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
    let run = coverage_run(&harness_76, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [gap("//a:t", 2, "missing")]);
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
    let run = coverage_run(&harness_74, &[]);
    assert_eq!(run.code, 0i32, "{}", run.out);
    assert_eq!(run.errors, Vec::<String>::new(), "{}", run.out);
    assert_eq!(run.verdicts, [verdict("pass", 1, 1, Some(100))]);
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
    let run = coverage_run(&harness_73, &["--report=lcov=out.lcov"]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.reports, ["results", "lcov"], "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(
        run.gaps,
        [gap("//a:missing", 1, "missing")],
        "the partial report names the missing target artifact"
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
    let run = coverage_run(&harness_72, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    let events = json_events(&run.out);
    assert_eq!(
        finished_event(&events)["results_complete"],
        false,
        "{}",
        run.out
    );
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
    let run = coverage_run(&harness_71, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, missing_targets(2));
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
    let run = coverage_run(&harness_70, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(
        run.gaps,
        [
            gap("//a:bad", 1, "invalid"),
            gap("//a:missing", 1, "missing")
        ]
    );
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
    let run = coverage_run(&harness_69, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, missing_targets(5));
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
    let run = coverage_run(&harness_68, &[]);
    assert_eq!(run.code, 0i32, "{}", run.out);
    assert_eq!(run.errors, Vec::<String>::new(), "{}", run.out);
    assert_eq!(run.gaps, [], "an empty coverage.dat is evidence");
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
    let run = coverage_run(&harness_67, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(
        run.errors,
        ["incomplete_results", "bazel_failed"],
        "{}",
        run.out
    );
    assert_eq!(run.gaps, [gap("//a:missing", 1, "missing")]);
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
    let run = coverage_run(&harness_66, &["--report=lcov=out.lcov"]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(
        run.errors,
        ["report_failed", "incomplete_results"],
        "{}",
        run.out
    );
}
