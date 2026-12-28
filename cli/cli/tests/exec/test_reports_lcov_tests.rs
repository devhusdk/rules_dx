use super::test_reports_shared_tests::{
    HALF_LCOV, MINIMAL_LCOV, PY_SOURCES, coverage_run, gap, owning_a, verdict, with_sources,
};
use super::test_support::{Harness, coverage_minimums, test_result_line, write_bep_artifact};
use std::fs;

#[test]
fn coverage_lcov_file_report_succeeds() {
    let harness = Harness::new("cov-ok");
    let uri = write_bep_artifact(&harness, "coverage.dat", MINIMAL_LCOV.as_bytes());
    let harness_113 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_113.run(&["coverage", "--output=text", "--report=lcov=out.lcov"]);
    assert_eq!(code, 0i32, "{out}");
    let document = fs::read(harness_113.workspace.join("out.lcov")).expect("lcov");
    assert_eq!(document, MINIMAL_LCOV.as_bytes());
}

#[test]
fn coverage_writes_one_record_for_a_file_that_several_tests_cover() {
    let first = "TN:one\nSF:src/a.py\nFN:1,3,main\nFN:5,late\nFNDA:2,main\nFNDA:0,late\nFNF:2\nFNH:1\nBRDA:2,0,0,3\nBRDA:2,0,1,-\nBRF:2\nBRH:1\nDA:1,2\nDA:2,0\nLF:2\nLH:1\nend_of_record\n";
    let second = "TN:two\nSF:src/a.py\nFN:1,3,main\nFNDA:5,main\nFNF:1\nFNH:1\nBRDA:2,0,0,4\nBRDA:2,0,1,0\nBRF:2\nBRH:1\nDA:1,3\nDA:5,1\nLF:2\nLH:2\nend_of_record\n";
    let merged = "SF:src/a.py\nFN:5,late\nFN:1,3,main\nFNDA:0,late\nFNDA:7,main\nFNF:2\nFNH:1\nBRDA:2,0,0,7\nBRDA:2,0,1,0\nBRF:2\nBRH:1\nDA:1,5\nDA:2,0\nDA:5,1\nLF:3\nLH:2\nend_of_record\n";
    for (name, third, want_code, want_gaps) in [
        ("cov-merged", None, 0i32, vec![]),
        (
            "cov-merged-invalid",
            Some("SF:src/a.py\nDA:1,9\n"),
            1i32,
            vec![gap("//a:third", 1, "invalid")],
        ),
    ] {
        let harness = Harness::new(name);
        let lines = [
            ("//a:first", Some(first)),
            ("//a:second", Some(second)),
            ("//a:third", third),
        ]
        .into_iter()
        .filter_map(|(label, document)| {
            let file = format!("{}.dat", label.trim_start_matches("//a:"));
            let uri = write_bep_artifact(&harness, &file, document?.as_bytes());
            Some(test_result_line(label, &[(String::from("test.lcov"), uri)]))
        })
        .collect();
        let covered = Harness {
            raw_bep: Some(lines),
            ..harness
        };
        let run = coverage_run(&covered, &["--report=lcov=out.lcov"]);
        assert_eq!(run.code, want_code, "{name}: {}", run.out);
        assert_eq!(run.gaps, want_gaps, "{name}");
        let document = fs::read_to_string(covered.workspace.join("out.lcov")).expect("lcov");
        assert_eq!(document, merged, "{name}");
    }
}

#[test]
fn coverage_invalid_tracefile_fails() {
    let harness = Harness::new("cov-bad");
    let uri = write_bep_artifact(&harness, "bad.dat", b"not lcov");
    let harness_112 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    };
    let run = coverage_run(&harness_112, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["incomplete_results"], "{}", run.out);
    assert_eq!(run.gaps, [gap("//a:t", 1, "invalid")]);
}

#[test]
fn coverage_skips_a_blank_tracefile_beside_a_valid_one() {
    for (name, blank) in [("empty", &b""[..]), ("whitespace", &b"  \n\t\n"[..])] {
        let harness = Harness::new(&format!("cov-{name}-skipped"));
        let blank_uri = write_bep_artifact(&harness, "blank.dat", blank);
        let valid_uri = write_bep_artifact(&harness, "valid.dat", MINIMAL_LCOV.as_bytes());
        let harness_111 = Harness {
            raw_bep: Some(vec![
                test_result_line("//a:blank", &[(String::from("test.lcov"), blank_uri)]),
                test_result_line("//a:valid", &[(String::from("test.lcov"), valid_uri)]),
            ]),
            ..harness
        };
        let harness_110 = owning_a(harness_111);
        coverage_minimums(&harness_110, "coverage_min = 100");
        let run = coverage_run(&harness_110, &[]);
        assert_eq!(run.code, 0i32, "{name}: {}", run.out);
        assert_eq!(run.verdicts, [verdict("pass", 1, 1, Some(100))], "{name}");
    }
}

#[test]
fn coverage_min_coverage_passes_at_threshold() {
    let harness = Harness::coverage("cov-threshold-ok", MINIMAL_LCOV.as_bytes());
    let harness_107 = owning_a(harness);
    coverage_minimums(&harness_107, "coverage_min = 100");
    let run = coverage_run(&harness_107, &[]);
    assert_eq!(run.code, 0i32, "{}", run.out);
    assert_eq!(run.verdicts, [verdict("pass", 1, 1, Some(100))]);
}

#[test]
fn coverage_merges_the_lcov_each_language_test_writes() {
    let cases = [
        (
            "php/tests/fixtures/hello/src/Hello/Greeter.php",
            "DA:13,1\nDA:17,1\nLF:2\nLH:2\n",
            100,
            2,
        ),
        (
            "julia/tests/fixtures/hello/src/Greet.jl",
            "DA:1,1\nDA:2,1\nLF:2\nLH:2\n",
            100,
            2,
        ),
        (
            "haskell/private/coverage/fixture/Greeter.hs",
            "DA:4,1\nDA:7,0\nLF:2\nLH:1\n",
            50,
            1,
        ),
        (
            "ocaml/tests/runtime/greet.ml",
            "DA:1,1\nDA:3,0\nLF:2\nLH:1\n",
            50,
            1,
        ),
    ];
    for (source, records, minimum, covered) in cases {
        let lcov = format!("SF:{source}\n{records}end_of_record\n");
        let harness = with_sources(
            Harness::coverage("cov-language", lcov.as_bytes()),
            &format!("v2 cell linux_x86_64\nprod source {source}\n"),
        );
        coverage_minimums(&harness, &format!("coverage_min = {minimum}"));
        let run = coverage_run(&harness, &[]);
        assert_eq!(run.code, 0i32, "{source}: {}", run.out);
        assert_eq!(
            run.verdicts,
            [verdict("pass", covered, 2, Some(minimum))],
            "{source}"
        );
    }
}

#[test]
fn coverage_minimum_comes_from_the_settings() {
    let harness = Harness::coverage("cov-threshold-config", HALF_LCOV.as_bytes());
    let harness_102 = with_sources(harness, PY_SOURCES);
    coverage_minimums(&harness_102, "coverage_min = 80");
    let run = coverage_run(&harness_102, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["coverage_below_minimum"], "{}", run.out);
    assert_eq!(run.verdicts, [verdict("fail", 1, 2, Some(80))]);
}

#[test]
fn coverage_rejects_an_out_of_range_minimum() {
    let harness = Harness::coverage("cov-threshold-config-bad", HALF_LCOV.as_bytes());
    coverage_minimums(&harness, "coverage_min = 101");
    let run = coverage_run(&harness, &[]);
    assert_eq!(run.code, 2i32, "{}", run.out);
    assert_eq!(run.errors, ["invalid_config"], "{}", run.out);
}

#[test]
fn coverage_min_coverage_fails_below_threshold() {
    let harness = Harness::coverage("cov-threshold-low", HALF_LCOV.as_bytes());
    let harness_100 = with_sources(harness, PY_SOURCES);
    coverage_minimums(&harness_100, "coverage_min = 80");
    let run = coverage_run(&harness_100, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["coverage_below_minimum"], "{}", run.out);
    assert_eq!(run.verdicts, [verdict("fail", 1, 2, Some(80))]);
}

#[test]
fn coverage_min_coverage_fails_without_executable_lines() {
    let harness = Harness::coverage("cov-threshold-empty", b"SF:src/a.py\nend_of_record\n");
    let harness_98 = with_sources(harness, PY_SOURCES);
    coverage_minimums(&harness_98, "coverage_min = 80");
    let run = coverage_run(&harness_98, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["coverage_below_minimum"], "{}", run.out);
    assert_eq!(run.verdicts, [verdict("fail", 0, 0, Some(80))]);
}

#[test]
fn coverage_min_coverage_rejects_invalid_markers() {
    let harness = Harness::new("cov-threshold-markers");
    let source = harness.workspace.join("src/lib.rs");
    dx_testing::write(&source, "// LCOV_EXCL_LINE\nfn a() {}\n");
    let uri = write_bep_artifact(
        &harness,
        "coverage.dat",
        b"SF:src/lib.rs\nDA:1,1\nDA:2,1\nend_of_record\n",
    );
    let harness_97 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    };
    let harness_96 = with_sources(harness_97, "v2 cell linux_x86_64\nprod source src/lib.rs\n");
    coverage_minimums(&harness_96, "coverage_min = 80");
    let run = coverage_run(&harness_96, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(
        run.errors,
        ["coverage_below_minimum", "coverage_sources_incomplete"],
        "{}",
        run.out
    );
}

#[test]
fn coverage_min_coverage_counts_d_sources() {
    let harness = Harness::new("cov-threshold-d");
    let source = harness.workspace.join("src/adder.d");
    dx_testing::write(&source, "int add(int a, int b) {\n    return a + b;\n}\n");
    let uri = write_bep_artifact(
        &harness,
        "coverage.dat",
        b"SF:src/adder.d\nDA:1,1\nDA:2,0\nend_of_record\n",
    );
    let harness_95 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    };
    let harness_94 = with_sources(
        harness_95,
        "v2 cell linux_x86_64\nprod source src/adder.d\n",
    );
    coverage_minimums(&harness_94, "coverage_min = 80");
    let run = coverage_run(&harness_94, &[]);
    assert_eq!(run.code, 1i32, "{}", run.out);
    assert_eq!(run.errors, ["coverage_below_minimum"], "{}", run.out);
    assert_eq!(run.verdicts, [verdict("fail", 1, 2, Some(80))]);
}
