use super::test_reports_shared_tests::{
    HALF_LCOV, MINIMAL_LCOV, PY_SOURCES, owning_a, with_sources,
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
    let (code, _, err) = harness_112.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32);
    assert!(err.contains("incomplete_results"), "{err}");
}

#[test]
fn coverage_empty_tracefile_skipped_when_valid_present() {
    let harness = Harness::new("cov-empty-skipped");
    let empty_uri = write_bep_artifact(&harness, "empty.dat", b"");
    let valid_uri = write_bep_artifact(&harness, "valid.dat", MINIMAL_LCOV.as_bytes());
    let harness_111 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:empty", &[(String::from("test.lcov"), empty_uri)]),
            test_result_line("//a:valid", &[(String::from("test.lcov"), valid_uri)]),
        ]),
        ..harness
    };
    let harness_110 = owning_a(harness_111);
    coverage_minimums(&harness_110, "min = 100");
    let (code, _, err) = harness_110.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("meets minimum 100%"), "{err}");
}

#[test]
fn coverage_whitespace_only_tracefile_skipped() {
    let harness = Harness::new("cov-ws-skipped");
    let ws_uri = write_bep_artifact(&harness, "ws.dat", b"  \n\t\n");
    let valid_uri = write_bep_artifact(&harness, "valid.dat", MINIMAL_LCOV.as_bytes());
    let harness_109 = Harness {
        raw_bep: Some(vec![
            test_result_line("//a:ws", &[(String::from("test.lcov"), ws_uri)]),
            test_result_line("//a:valid", &[(String::from("test.lcov"), valid_uri)]),
        ]),
        ..harness
    };
    let harness_108 = owning_a(harness_109);
    coverage_minimums(&harness_108, "min = 100");
    let (code, _, err) = harness_108.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("meets minimum 100%"), "{err}");
}

#[test]
fn coverage_min_coverage_passes_at_threshold() {
    let harness = Harness::coverage("cov-threshold-ok", MINIMAL_LCOV.as_bytes());
    let harness_107 = owning_a(harness);
    coverage_minimums(&harness_107, "min = 100");
    let (code, _, err) = harness_107.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("meets minimum 100%"), "{err}");
}

#[test]
fn coverage_merges_the_lcov_a_php_test_writes() {
    let lcov = "SF:php/tests/fixtures/hello/src/Hello/Greeter.php\nDA:13,1\nDA:17,1\nLF:2\nLH:2\nend_of_record\n";
    let harness = Harness::coverage("cov-php-pcov", lcov.as_bytes());
    let harness_106 = with_sources(
        harness,
        "v2 cell linux_x86_64\nprod source php/tests/fixtures/hello/src/Hello/Greeter.php\n",
    );
    coverage_minimums(&harness_106, "min = 100");
    let (code, _, err) = harness_106.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("(2/2 lines) meets minimum 100%"), "{err}");
}

#[test]
fn coverage_merges_the_lcov_a_julia_test_writes() {
    let lcov =
        "SF:julia/tests/fixtures/hello/src/Greet.jl\nDA:1,1\nDA:2,1\nLF:2\nLH:2\nend_of_record\n";
    let harness = Harness::coverage("cov-julia", lcov.as_bytes());
    let harness_105 = with_sources(
        harness,
        "v2 cell linux_x86_64\nprod source julia/tests/fixtures/hello/src/Greet.jl\n",
    );
    coverage_minimums(&harness_105, "min = 100");
    let (code, _, err) = harness_105.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("(2/2 lines) meets minimum 100%"), "{err}");
}

#[test]
fn coverage_merges_the_lcov_a_haskell_test_writes() {
    let lcov = "SF:haskell/private/coverage/fixture/Greeter.hs\nDA:4,1\nDA:7,0\nLF:2\nLH:1\nend_of_record\n";
    let harness = Harness::coverage("cov-haskell-hpc", lcov.as_bytes());
    let harness_104 = with_sources(
        harness,
        "v2 cell linux_x86_64\nprod source haskell/private/coverage/fixture/Greeter.hs\n",
    );
    coverage_minimums(&harness_104, "min = 50");
    let (code, _, err) = harness_104.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains("50.00% (1/2 lines) meets minimum 50%"),
        "{err}"
    );
}

#[test]
fn coverage_merges_the_lcov_an_ocaml_test_writes() {
    let lcov = "SF:ocaml/tests/runtime/greet.ml\nDA:1,1\nDA:3,0\nLF:2\nLH:1\nend_of_record\n";
    let harness = Harness::coverage("cov-ocaml-bisect", lcov.as_bytes());
    let harness_103 = with_sources(
        harness,
        "v2 cell linux_x86_64\nprod source ocaml/tests/runtime/greet.ml\n",
    );
    coverage_minimums(&harness_103, "min = 50");
    let (code, _, err) = harness_103.run(&["coverage", "--output=text"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(
        err.contains("50.00% (1/2 lines) meets minimum 50%"),
        "{err}"
    );
}

#[test]
fn coverage_minimum_comes_from_dx_toml() {
    let harness = Harness::coverage("cov-threshold-config", HALF_LCOV.as_bytes());
    let harness_102 = with_sources(harness, PY_SOURCES);
    harness_102.write_source("dx.toml", "schema_version = 1\n[coverage]\nmin = 80\n");
    let (code, _, err) = harness_102.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("coverage_below_minimum"), "{err}");
    assert!(err.contains("50.00% (1/2 lines)"), "{err}");
}

#[test]
fn coverage_rejects_an_out_of_range_dx_toml_minimum() {
    let harness = Harness::coverage("cov-threshold-config-bad", HALF_LCOV.as_bytes());
    harness.write_source("dx.toml", "schema_version = 1\n[coverage]\nmin = 101\n");
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("[coverage] min = 101"), "{err}");
}

#[test]
fn coverage_min_coverage_fails_below_threshold() {
    let harness = Harness::coverage("cov-threshold-low", HALF_LCOV.as_bytes());
    let harness_100 = with_sources(harness, PY_SOURCES);
    coverage_minimums(&harness_100, "min = 80");
    let (code, _, err) = harness_100.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("coverage_below_minimum"), "{err}");
    assert!(err.contains("50.00% (1/2 lines)"), "{err}");
}

#[test]
fn coverage_min_coverage_failure_reports_json_event() {
    let harness = Harness::coverage("cov-threshold-json", HALF_LCOV.as_bytes());
    let harness_99 = with_sources(harness, PY_SOURCES);
    coverage_minimums(&harness_99, "min = 80");
    let (code, out, _) = harness_99.run(&["coverage", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(out.contains("coverage_below_minimum"), "{out}");
}

#[test]
fn coverage_min_coverage_fails_without_executable_lines() {
    let harness = Harness::coverage("cov-threshold-empty", b"SF:src/a.py\nend_of_record\n");
    let harness_98 = with_sources(harness, PY_SOURCES);
    coverage_minimums(&harness_98, "min = 80");
    let (code, _, err) = harness_98.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("no executable lines"), "{err}");
}

#[test]
fn coverage_min_coverage_rejects_invalid_markers() {
    let harness = Harness::new("cov-threshold-markers");
    let source = harness.workspace.join("src/lib.rs");
    fs::create_dir_all(source.parent().expect("parent")).expect("mkdir");
    fs::write(&source, "// LCOV_EXCL_LINE\nfn a() {}\n").expect("write");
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
    coverage_minimums(&harness_96, "min = 80");
    let (code, _, err) = harness_96.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("coverage_below_minimum"), "{err}");
}

#[test]
fn coverage_min_coverage_counts_d_sources() {
    let harness = Harness::new("cov-threshold-d");
    let source = harness.workspace.join("src/adder.d");
    fs::create_dir_all(source.parent().expect("parent")).expect("mkdir");
    fs::write(&source, "int add(int a, int b) {\n    return a + b;\n}\n").expect("write");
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
    coverage_minimums(&harness_94, "min = 80");
    let (code, _, err) = harness_94.run(&["coverage", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("coverage_below_minimum"), "{err}");
    assert!(err.contains("1/2 lines"), "{err}");
}
