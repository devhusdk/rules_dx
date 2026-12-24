use super::test_reports_shared_tests::{
    MINIMAL_LCOV, MINIMAL_TEST_XML, coverage_run, gap, missing_uri, owning_a, verdict,
};
use super::test_support::{
    Harness, coverage_minimums, finished_event, json_events, test_result_identity_line,
    test_result_line, write_bep_artifact,
};
use dx_exec_core::guidance::EVIDENCE_GAP_NEXT;
use std::fs;

struct Evidence {
    broken: &'static [(&'static str, Option<&'static str>)],
    file: &'static str,
    name: &'static str,
    passing: usize,
}

impl Evidence {
    fn gaps(&self) -> Vec<(String, u64, String)> {
        self.broken
            .iter()
            .map(|&(label, content)| {
                let kind = if content.is_some() {
                    "invalid"
                } else {
                    "missing"
                };
                gap(label, 1, kind)
            })
            .collect()
    }

    fn harness(&self) -> Harness {
        let harness = Harness::new(self.name);
        let passing = (0..self.passing).map(|index| {
            let uri = write_bep_artifact(
                &harness,
                &format!("ok-{index}.dat"),
                MINIMAL_LCOV.as_bytes(),
            );
            (format!("//a:ok{index}"), uri)
        });
        let broken = self
            .broken
            .iter()
            .enumerate()
            .map(|(index, &(label, content))| {
                let file = format!("broken-{index}.dat");
                let uri = content.map_or_else(
                    || missing_uri(&file),
                    |text| write_bep_artifact(&harness, &file, text.as_bytes()),
                );
                (label.to_owned(), uri)
            });
        let lines = passing
            .chain(broken)
            .map(|(label, uri)| test_result_line(&label, &[(self.file.to_owned(), uri)]))
            .collect::<Vec<_>>();
        Harness {
            raw_bep: Some(lines),
            ..harness
        }
    }
}

#[test]
fn coverage_fails_on_every_missing_or_invalid_artifact() {
    let cases: [(i32, &[&str], Evidence); 6] = [
        (
            0,
            &["incomplete_results"],
            Evidence {
                broken: &[("//a:t", None)],
                file: "coverage.dat",
                name: "cov-unreadable",
                passing: 0,
            },
        ),
        (
            0,
            &["incomplete_results"],
            Evidence {
                broken: &[("//a:missing", None)],
                file: "coverage.dat",
                name: "cov-partial-missing",
                passing: 4,
            },
        ),
        (
            0,
            &["incomplete_results"],
            Evidence {
                broken: &[("//a:missing0", None), ("//a:missing1", None)],
                file: "coverage.dat",
                name: "cov-partial-two",
                passing: 6,
            },
        ),
        (
            0,
            &["incomplete_results"],
            Evidence {
                broken: &[("//a:bad", Some("not lcov")), ("//a:missing", None)],
                file: "test.lcov",
                name: "cov-mixed-two",
                passing: 6,
            },
        ),
        (
            0,
            &["incomplete_results"],
            Evidence {
                broken: &[
                    ("//a:missing0", None),
                    ("//a:missing1", None),
                    ("//a:missing2", None),
                    ("//a:missing3", None),
                    ("//a:missing4", None),
                ],
                file: "coverage.dat",
                name: "cov-partial-majority",
                passing: 2,
            },
        ),
        (
            1,
            &["incomplete_results", "bazel_failed"],
            Evidence {
                broken: &[("//a:missing", None)],
                file: "coverage.dat",
                name: "cov-partial-bazelfail",
                passing: 1,
            },
        ),
    ];
    for (bazel_code, errors, evidence) in cases {
        let harness = Harness {
            bazel_code,
            ..evidence.harness()
        };
        let run = coverage_run(&harness, &[]);
        assert_eq!(run.code, 1i32, "{}: {}", evidence.name, run.out);
        assert_eq!(run.errors, errors, "{}: {}", evidence.name, run.out);
        assert_eq!(run.gaps, evidence.gaps(), "{}", evidence.name);
    }
}

#[test]
fn coverage_gives_no_verdict_on_incomplete_evidence() {
    for evidence in [
        Evidence {
            broken: &[("//a:missing", None)],
            file: "coverage.dat",
            name: "cov-missing-threshold",
            passing: 4,
        },
        Evidence {
            broken: &[("//a:bad", Some("not lcov"))],
            file: "coverage.dat",
            name: "cov-invalid-threshold",
            passing: 1,
        },
    ] {
        let harness = evidence.harness();
        coverage_minimums(&harness, "coverage_min = 100");
        let run = coverage_run(&harness, &[]);
        assert_eq!(run.code, 1i32, "{}: {}", evidence.name, run.out);
        assert_eq!(
            run.errors,
            ["incomplete_results"],
            "{}: {}",
            evidence.name,
            run.out
        );
        assert_eq!(run.gaps, evidence.gaps(), "{}", evidence.name);
        assert_eq!(run.verdicts, [], "{}", evidence.name);
        assert_eq!(
            finished_event(&json_events(&run.out))["results_complete"],
            false,
            "{}: {}",
            evidence.name,
            run.out
        );
    }
}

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
    coverage_minimums(&harness_77, "coverage_min = 100");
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
    coverage_minimums(&harness_74, "coverage_min = 100");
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
