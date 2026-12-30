use super::Evidence;
use super::LiveTests;
use super::Sources;
use super::Streamed;
use super::account;
use super::account::LOG_TAIL_BYTES;
use super::live::PROGRESS_EVERY;
use super::stable_exec_path;
use core::fmt::Write as _;
use dx_bep::TestEvents;
use dx_error::code::ErrorCode;
use dx_lcov::{CellAccount, LcovFiles};
use dx_output::OutputMode;
use dx_output::TestCase;
use dx_output::TestOutcome;
use dx_plan::plan::WorkflowVerb;
use dx_plan::reports;
use dx_plan::reports::Destination;
use dx_testing::cli::next_steps;
use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::time::Instant;

const MINIMAL_TEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><testsuites><testsuite name="s"><testcase name="passes" classname="c" time="0.1"/></testsuite></testsuites>"#;

struct EmptyReports;

impl dx_bep::ArtifactReader for EmptyReports {
    fn read_artifact(&self, _path: &Path) -> io::Result<Vec<u8>> {
        Ok(b"\n".to_vec())
    }
}

#[test]
fn log_tail_keeps_last_forty_lines() {
    let text: String = (1i32..=50i32)
        .map(|num| format!("line {num}\n"))
        .collect::<Vec<_>>()
        .concat();
    let want: Vec<String> = (11i32..=50i32).map(|num| format!("line {num}")).collect();
    assert_eq!(account::log_tail(text.as_bytes()), Some(want.join("\n")));
}

#[test]
fn log_tail_drops_partial_first_line_when_capped() {
    let lines: Vec<String> = (0i32..40i32)
        .map(|num| format!("{num:02}{}", "x".repeat(298)))
        .collect();
    let tail = account::log_tail(lines.join("\n").as_bytes()).unwrap();
    assert!(tail.len() <= LOG_TAIL_BYTES);
    let got: Vec<&str> = tail.split('\n').collect();
    assert!(got.iter().all(|left| left.len() == 300));
    assert_eq!(
        got,
        lines[40 - got.len()..]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    assert!(!tail.starts_with('\n'));
}

#[test]
fn a_log_tail_read_from_the_end_of_the_file_matches_the_tail_of_the_whole_log() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-reports-log-tail-");
    let mut numbered = String::new();
    for num in 0i32..5000i32 {
        writeln!(numbered, "line {num}").unwrap_or_default();
    }
    let mut wide = String::new();
    for num in 0i32..100i32 {
        write!(wide, "{num:03}{}\r\n", "\u{65e5}".repeat(150)).unwrap_or_default();
    }
    let one_line = "x".repeat(4 * LOG_TAIL_BYTES);
    for (name, text) in [
        ("short", "a\nb\n"),
        ("numbered", numbered.as_str()),
        ("wide", wide.as_str()),
        ("one_line", one_line.as_str()),
        ("blank", "\n\n"),
    ] {
        let log = dir.path().join(name);
        fs::write(&log, text).expect("log");
        assert_eq!(
            account::read_log_tail(&log),
            account::log_tail(text.as_bytes()),
            "{name}"
        );
    }
    assert_eq!(account::read_log_tail(&dir.path().join("missing")), None);
}

#[test]
fn coverage_sources_returns_the_write_code_when_stdout_fails() {
    let account = CellAccount::default();
    let got = super::coverage_sources(
        &Sources::default(),
        &account,
        OutputMode::Json,
        false,
        &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
        &mut Vec::new(),
    );
    assert_eq!(got, Err(dx_process::broken_pipe_code()));
}

#[test]
fn an_exec_path_reads_the_same_on_every_host() {
    let execroot = "/home/someone/.cache/bazel/_bazel_x/abc123/execroot/_main";
    assert_eq!(
        stable_exec_path(Path::new(&format!(
            "{execroot}/bazel-out/k8-fastbuild/bin/env/shard/doctor_test/test.xml"
        ))),
        "env/shard/doctor_test/test.xml"
    );
    assert_eq!(
        stable_exec_path(Path::new(&format!(
            "{execroot}/bazel-out/x64_windows-fastbuild/bin/env/shard/doctor_test/test.xml"
        ))),
        "env/shard/doctor_test/test.xml",
        "the configuration does not reach the report"
    );
    assert_eq!(
        stable_exec_path(Path::new(&format!("{execroot}/bin/env/shard/test.xml"))),
        "env/shard/test.xml"
    );
}

#[test]
fn a_windows_exec_path_keeps_its_forward_slashes() {
    assert_eq!(
        stable_exec_path(Path::new(
            "C:/bz/out/execroot/_main/bazel-out/x64_windows-fastbuild/bin/env/shard/test.xml"
        )),
        "env/shard/test.xml"
    );
}

#[test]
fn a_path_outside_the_build_directory_keeps_its_file_name() {
    assert_eq!(
        stable_exec_path(Path::new("/tmp/somewhere/test.xml")),
        "test.xml"
    );
    assert_eq!(stable_exec_path(Path::new("test.xml")), "test.xml");
}

#[test]
fn a_testlogs_path_keeps_its_package_and_identity() {
    let execroot = "/home/someone/.cache/bazel/_bazel_x/abc123/execroot/_main";
    assert_eq!(
        stable_exec_path(Path::new(&format!(
            "{execroot}/bazel-out/k8-fastbuild/testlogs/cli/bep/dx_bep_test/run_2_of_2/test.xml"
        ))),
        "cli/bep/dx_bep_test/run_2_of_2/test.xml"
    );
    assert_eq!(
        stable_exec_path(Path::new("/ws/bazel-testlogs/a/t/shard_1_of_2/test.xml")),
        "a/t/shard_1_of_2/test.xml"
    );
}

fn evidence(problems: &[&str]) -> Evidence {
    let mut evidence = Evidence::default();
    for problem in problems {
        evidence.record((*problem).to_owned());
    }
    evidence
}

#[test]
fn evidence_gap_names_what_made_results_incomplete() {
    assert_eq!(
        super::evidence_gap(true, &evidence(&[]), "none reported"),
        Some("none reported".to_owned())
    );
    assert_eq!(
        super::evidence_gap(true, &evidence(&["a", "b"]), "none reported"),
        Some("a".to_owned())
    );
    assert_eq!(
        super::evidence_gap(false, &evidence(&["a", "b"]), "none reported"),
        Some("2 missing or invalid results: a".to_owned())
    );
    assert_eq!(
        super::evidence_gap(false, &evidence(&[]), "none reported"),
        None
    );
}

fn located(xml: &str) -> Vec<(Option<String>, Option<u64>)> {
    let cases = reports::parse_test_xml(xml.as_bytes(), 0, 0).expect("cases");
    cases
        .iter()
        .map(|case| {
            let found = account::test_case(case);
            (found.file, found.line)
        })
        .collect()
}

#[test]
fn a_case_takes_file_and_line_from_the_report_attributes() {
    let xml = r#"<testsuites><testsuite name="s"><testcase name="a" file="t/a_test.py" line="7"><failure message="x:9: no">trace</failure></testcase></testsuite></testsuites>"#;
    assert_eq!(located(xml), [(Some("t/a_test.py".to_owned()), Some(7))]);
}

#[test]
fn a_case_takes_file_and_line_from_the_failure_message() {
    let xml = r#"<testsuites><testsuite name="s"><testcase name="a"><failure message="foo_test.go:42: got 1">t</failure></testcase><testcase name="b"><error>at Foo.method(Foo.java:17)</error></testcase></testsuite></testsuites>"#;
    assert_eq!(
        located(xml),
        [
            (Some("foo_test.go".to_owned()), Some(42)),
            (Some("Foo.java".to_owned()), Some(17)),
        ]
    );
}

#[test]
fn a_case_without_a_location_leaves_file_and_line_unset() {
    let xml = r#"<testsuites><testsuite name="s"><testcase name="a"><failure message="took 12:30:45 at /abs/x.rs:3">t</failure></testcase><testcase name="b"/></testsuite></testsuites>"#;
    assert_eq!(located(xml), [(None, None), (None, None)]);
}

#[test]
fn parse_cases_stamps_run_and_configuration() {
    let result = dx_bep::TestResultRecord {
        label: "//a:t".to_owned(),
        configuration: Some("cfg".to_owned()),
        run: 2,
        shard: 3,
        attempt: 1,
        status: Some("PASSED".to_owned()),
        cached: None,
        duration_millis: None,
        size: None,
        strategy: None,
        timeout_seconds: None,
        files: Vec::new(),
    };
    let cases = super::parse_cases(&result, MINIMAL_TEST_XML.as_bytes()).expect("cases");
    assert!(!cases.is_empty(), "expected non-empty");
    for case in &cases {
        assert_eq!(case.run, 1);
        assert_eq!(case.configuration.as_deref(), Some("cfg"));
    }
    drop(super::parse_cases(&result, b"no elements").expect_err("expected an error"));
}

#[test]
fn coverage_summary_prints_the_total_and_the_worst_files() {
    let mut account = CellAccount {
        eligible_lines: 20,
        covered_lines: 13,
        ..CellAccount::default()
    };
    for (path, counts) in [("a.rs", (10, 10)), ("b.rs", (3, 6)), ("c.rs", (0, 4))] {
        let _unused = account.file_lines.insert(path.to_owned(), counts);
    }
    let text = OutputMode::Text { quiet: false };
    let mut err = Vec::new();
    super::coverage_summary(&account, true, text, &mut err);
    let got = String::from_utf8(err).unwrap();
    assert!(got.contains("dx: coverage 65.0% (13/20 lines)"), "{got}");
    assert!(!got.contains("a.rs"), "{got}");
    assert!(
        got.find("c.rs").unwrap() < got.find("b.rs").unwrap(),
        "{got}"
    );
    let mut no_total_err = Vec::new();
    super::coverage_summary(&account, false, text, &mut no_total_err);
    assert!(
        !String::from_utf8(no_total_err)
            .unwrap()
            .contains("dx: coverage 65")
    );
    let mut json_err = Vec::new();
    super::coverage_summary(&account, true, OutputMode::Json, &mut json_err);
    assert!(json_err.is_empty(), "{json_err:?}");
}

#[test]
fn coverage_threshold_passes_without_minimum_and_fails_on_incomplete_evidence() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let sources = Sources::default();
    let text = OutputMode::Text { quiet: false };
    assert_eq!(
        super::coverage_threshold(None, None, &sources, text, &mut out, &mut err),
        Ok(true)
    );
    assert_eq!(
        super::coverage_threshold(Some(80), None, &sources, text, &mut out, &mut err),
        Ok(false)
    );
    assert!(out.is_empty() && err.is_empty());
}

#[test]
fn coverage_text_prints_the_account_the_unavailable_reason_and_each_coded_gap() {
    let account = CellAccount {
        cell: "linux_x86_64".to_owned(),
        raw_lines: 2,
        excluded_lines: 1,
        eligible_lines: 1,
        covered_lines: 1,
        eligible_files: 1,
        support_files: 1,
        errors: vec!["production source absent from coverage report: src/b.py".to_owned()],
        ..CellAccount::default()
    };
    let sources = Sources {
        tracked_unavailable: Some("tracked sources unavailable: not a Git work tree".to_owned()),
        ..Sources::default()
    };
    let text = OutputMode::Text { quiet: false };
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        super::coverage_sources(&sources, &account, text, true, &mut out, &mut err),
        Ok(false)
    );
    assert_eq!(
        super::coverage_threshold(
            Some(100),
            Some(&account),
            &sources,
            text,
            &mut out,
            &mut err
        ),
        Ok(false)
    );
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(
        String::from_utf8(err).unwrap(),
        format!(
            "dx: coverage sources linux_x86_64: 2 raw, 1 excluded, 1 eligible, 1 covered lines; 1 eligible, 1 support, 0 excluded, 0 unsupported files\n\
         dx: tracked sources unavailable: not a Git work tree\n\
         dx: coverage_sources_incomplete: production source absent from coverage report: src/b.py\n\
         {}\n\
         {}\n\
         dx: coverage 100.00% (1/1 lines) on linux_x86_64 has 1 coverage source gap (see coverage_sources_incomplete); minimum 100% (coverage_below_minimum)\n",
            ErrorCode::CoverageSourcesIncomplete.explanation(),
            ErrorCode::CoverageSourcesIncomplete.next()
        )
    );
}

#[test]
fn a_missed_coverage_minimum_ends_with_its_next_step() {
    let account = CellAccount {
        eligible_lines: 2,
        covered_lines: 1,
        ..CellAccount::default()
    };
    for (minimum, met) in [(50u32, true), (80u32, false)] {
        let mut err = Vec::new();
        assert_eq!(
            super::coverage_threshold(
                Some(minimum),
                Some(&account),
                &Sources::default(),
                OutputMode::Text { quiet: false },
                &mut Vec::new(),
                &mut err
            ),
            Ok(met)
        );
        let text = String::from_utf8(err).unwrap();
        assert_eq!(next_steps(&text).is_empty(), met, "{text}");
    }
}

#[test]
fn announce_incomplete_returns_the_stdout_code_when_stdout_breaks() {
    let mut err = Vec::new();
    assert_eq!(
        super::announce_incomplete(
            OutputMode::Json,
            &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
            &mut err,
            "no test.xml"
        ),
        Err(dx_process::broken_pipe_code())
    );
}

#[test]
fn coverage_threshold_returns_the_stdout_code_when_stdout_breaks() {
    let mut err = Vec::new();
    let account = CellAccount::default();
    assert_eq!(
        super::coverage_threshold(
            Some(80),
            Some(&account),
            &Sources::default(),
            OutputMode::Json,
            &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
            &mut err,
        ),
        Err(dx_process::broken_pipe_code())
    );
}

#[test]
fn a_text_report_announcement_returns_the_stdout_code_when_stdout_breaks() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-report-sink-broken-");
    let mut err = Vec::new();
    let mut sink = super::ReportSink {
        out: &mut dx_test_scratch::FailingWriter(ErrorKind::BrokenPipe),
        err: &mut err,
        output: OutputMode::Text { quiet: false },
        workspace: dir.path(),
        stdout_report: false,
    };
    let got = sink.write(
        "junit",
        &Destination::File("junit.xml".to_owned()),
        "<testsuites/>",
        true,
    );
    assert_eq!(got, Err(dx_process::broken_pipe_code()));
    assert!(dir.path().join("junit.xml").is_file());
}

#[test]
fn results_document_fails_on_an_outcome_without_a_target() {
    let outcome = TestOutcome {
        outcome: "passed".to_owned(),
        ..TestOutcome::default()
    };
    drop(super::results_document(&[outcome], true, 0, "run").expect_err("expected an error"));
}

#[test]
fn an_outcome_that_fails_to_build_ends_the_stream_once() {
    let outcome = TestOutcome {
        outcome: "failed".to_owned(),
        ..TestOutcome::default()
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let ended = super::emit_outcomes(
        OutputMode::Json,
        &mut out,
        &mut err,
        &[outcome],
        &[],
        &Streamed::default(),
    );
    assert_eq!(ended.err(), Some(dx_process::operational_code()));
    let events: Vec<serde_json::Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event["event"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["error", "command_finished"], "{events:?}");
    assert_eq!(events[0]["code"], "invalid_result");
}

#[test]
fn text_failure_prints_the_log_tail_under_the_failed_line() {
    let outcome = TestOutcome {
        log_path: Some("bazel-out/t/test.log".to_owned()),
        log_tail: Some("first\nboom happened".to_owned()),
        outcome: "failed".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    };
    let mut err = Vec::new();
    super::report::write_failed_line(&mut err, &outcome);
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "dx: failed: //a:t (log: bazel-out/t/test.log)\n  first\n  boom happened\n"
    );
}

fn coverage_run(statuses: &[(&str, &str)]) -> TestEvents {
    TestEvents {
        results: statuses
            .iter()
            .map(|entry| {
                let (label, status) = (&entry.0, &entry.1);
                dx_bep::TestResultRecord {
                    label: (*label).to_owned(),
                    configuration: None,
                    run: 1,
                    shard: 0,
                    attempt: 1,
                    status: Some((*status).to_owned()),
                    cached: None,
                    duration_millis: None,
                    size: None,
                    strategy: None,
                    timeout_seconds: None,
                    files: vec![dx_bep::TestResultFile {
                        name: "coverage.dat".to_owned(),
                        exec_path: Path::new("bazel-testlogs")
                            .join(label.trim_start_matches("//"))
                            .join("coverage.dat"),
                    }],
                }
            })
            .collect(),
        ended: true,
        ..TestEvents::default()
    }
}

#[test]
fn passing_tests_with_only_empty_coverage_reports_are_complete() {
    let events = coverage_run(&[("//a:sh_test", "PASSED"), ("//b:bench", "PASSED")]);
    let collected = super::collect_lcov(
        &events,
        &super::summary_statuses(&events),
        &EmptyReports,
        Evidence::default(),
        Sources::default(),
        &mut Vec::new(),
    );
    assert_eq!(collected.gap, None);
    assert_eq!(collected.empty_coverage, 2);
    assert_eq!(collected.lcov, LcovFiles::new());
    let mut err = Vec::new();
    super::announce_empty_coverage(
        OutputMode::Text { quiet: false },
        &mut Vec::new(),
        &mut err,
        collected.empty_coverage,
    )
    .expect("notice");
    let notice = String::from_utf8_lossy(&err);
    assert!(notice.contains("coverage_empty"), "{notice}");
    assert!(notice.contains("empty coverage"), "{notice}");
    let failed = coverage_run(&[("//a:sh_test", "PASSED"), ("//b:bench", "FAILED")]);
    let failed_collected = super::collect_lcov(
        &failed,
        &super::summary_statuses(&failed),
        &EmptyReports,
        Evidence::default(),
        Sources::default(),
        &mut Vec::new(),
    );
    assert_eq!(failed_collected.empty_coverage, 0);
    assert!(failed_collected.gap.is_some(), "{:?}", failed_collected.gap);
}

#[test]
fn a_test_xml_over_the_artifact_limit_is_an_evidence_gap_naming_the_file() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-reports-capped-");
    let xml = dir.path().join("test.xml");
    fs::write(&xml, MINIMAL_TEST_XML).expect("xml");
    let size = u64::try_from(MINIMAL_TEST_XML.len()).expect("size");
    let mut events = coverage_run(&[("//a:t", "PASSED")]);
    events.results[0].files = vec![dx_bep::TestResultFile {
        name: "test.xml".to_owned(),
        exec_path: xml,
    }];
    let summaries = super::summary_statuses(&events);
    for (limit, cases) in [(size, 1usize), (size - 1, 0)] {
        let collected = super::collect_test_xml(
            &events,
            &summaries,
            &account::CappedArtifacts { limit },
            Evidence::default(),
            false,
            &mut Vec::new(),
        );
        let found: usize = collected.suites.iter().map(|suite| suite.1.len()).sum();
        assert_eq!(found, cases, "limit {limit}");
        if cases == 0 {
            let gap = collected.gap.expect("an over-limit report is a gap");
            assert!(
                gap.contains("test.xml") && gap.contains(&format!("{size} bytes is over")),
                "{gap}"
            );
        } else {
            assert_eq!(collected.gap, None);
        }
    }
}

fn bep_line(event: &serde_json::Value) -> String {
    format!("{event}\n")
}

fn encoded(stream: &str) -> Vec<u8> {
    dx_bep_testing::encode_stream(stream).expect("bep fixture")
}

#[test]
fn a_live_run_stops_at_a_frame_length_that_is_not_a_varint() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-reports-live-bad-");
    let bep = dir.path().join("bep.bin");
    let mut stream = encoded(&bep_line(&serde_json::json!({
        "id": {"targetConfigured": {"label": "//a:t"}},
        "configured": {"testSize": "SMALL"},
    })));
    let bad = stream.len();
    stream.extend([0xffu8; 11]);
    fs::write(&bep, &stream).expect("bep");
    let start = Instant::now();
    let mut live = LiveTests::new(
        dir.path(),
        &bep,
        WorkflowVerb::Test,
        OutputMode::Json,
        start,
    );
    let (mut out, mut err) = (Vec::new(), Vec::new());
    live.poll(&mut out, &mut err, start, false);
    let stopped = String::from_utf8_lossy(&err).into_owned();
    assert_eq!(
        stopped,
        format!(
            "dx: test: stopped streaming test results: frame length at byte {bad} is not a varint\n"
        )
    );
    live.poll(&mut out, &mut err, start + PROGRESS_EVERY, true);
    assert_eq!(
        String::from_utf8_lossy(&err),
        stopped,
        "no polling after the error"
    );
    assert_eq!(out, b"");
}

#[test]
fn a_live_run_streams_finished_failures_and_lists_unfinished_tests_on_interrupt() {
    let dir = dx_test_scratch::tempdir("dx-exec-test-reports-live-");
    let bep = dir.path().join("bep.bin");
    let xml = dir.path().join("test.xml");
    fs::write(
        &xml,
        r#"<testsuites><testsuite name="s" tests="1"><testcase name="breaks"><failure message="no"/></testcase></testsuite></testsuites>"#,
    )
    .expect("xml");
    let configured = |label: &str| {
        bep_line(&serde_json::json!({
            "id": {"targetConfigured": {"label": label}},
            "configured": {"testSize": "SMALL"},
        }))
    };
    let mut stream = configured("//a:t");
    stream.push_str(&configured("//b:t"));
    fs::write(&bep, encoded(&stream)).expect("bep");
    let start = Instant::now();
    let mut live = LiveTests::new(
        dir.path(),
        &bep,
        WorkflowVerb::Test,
        OutputMode::Json,
        start,
    );
    let (mut out, mut err) = (Vec::new(), Vec::new());
    live.poll(&mut out, &mut err, start, false);
    stream.push_str(&bep_line(&serde_json::json!({
        "id": {"testResult": {"label": "//a:t", "run": 1i32, "shard": 1i32, "attempt": 1i32}},
        "testResult": {
            "status": "FAILED",
            "testActionOutput": [{"name": "test.xml", "uri": format!("file://{}", xml.display())}],
        },
    })));
    stream.push_str(&bep_line(&serde_json::json!({
        "id": {"testSummary": {"label": "//a:t"}},
        "testSummary": {"overallStatus": "FAILED"},
    })));
    fs::write(&bep, encoded(&stream)).expect("bep");
    live.poll(&mut out, &mut err, start + PROGRESS_EVERY, false);
    let events: Vec<serde_json::Value> = String::from_utf8(out.clone())
        .expect("utf-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .collect();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["event"], "test_outcome");
    assert_eq!(events[0]["target"], "//a:t");
    let progress = String::from_utf8_lossy(&err).into_owned();
    assert!(
        progress.contains("1/2 tests finished, 1 failed"),
        "{progress}"
    );
    assert!(!progress.contains("interrupted"), "{progress}");
    live.poll(&mut out, &mut err, start + PROGRESS_EVERY, true);
    let interrupted = String::from_utf8_lossy(&err).into_owned();
    assert!(interrupted.contains("(interrupted)"), "{interrupted}");
    assert!(
        interrupted.trim_end().ends_with("not finished: //b:t"),
        "{interrupted}"
    );
    let streamed = live.streamed();
    let failed = TestOutcome {
        target: "//a:t".to_owned(),
        outcome: "failed".to_owned(),
        run: Some(1),
        shard: Some(1),
        attempt: Some(1),
        ..TestOutcome::default()
    };
    assert!(streamed.contains(&failed));
}

#[test]
fn a_python_warning_that_failed_a_test_is_told_apart() {
    let outcome = |log: &str, superseded| TestOutcome {
        log_tail: Some(log.to_owned()),
        superseded,
        ..TestOutcome::default()
    };
    for (log, expected) in [
        (
            "E       ResourceWarning: unclosed file\ntests/test_app.py:6: ResourceWarning",
            true,
        ),
        ("File \"app.py\", line 3\nDeprecationWarning: old", true),
        (
            "E   pytest.PytestUnraisableExceptionWarning: x\ntests/test_app.py:1",
            true,
        ),
        (
            "tests/test_app.py:3: UserWarning: shown, not raised\nE   AssertionError: 1",
            false,
        ),
        (
            "INTERNALERROR> pytest.PytestDeprecationWarning: unset\nINTERNALERROR> x.py:1",
            true,
        ),
        ("WARNING Warning: from a.java", false),
        ("Warning: see app.py", false),
    ] {
        assert_eq!(
            super::failed_on_python_warning(&[outcome(log, false)]),
            expected,
            "{log}"
        );
        assert!(
            !super::failed_on_python_warning(&[outcome(log, true)]),
            "{log}"
        );
    }
}

#[test]
fn a_failed_test_that_reads_the_source_tree_is_told_apart() {
    let scratch = dx_test_scratch::tempdir("source-tree");
    let root = scratch.path();
    dx_test_scratch::write_file(root, "app/ReadsTest.java", "Path.of(\"src/main\")");
    dx_test_scratch::write_file(root, "app/LoadsTest.kt", "getResource(\"/a\")");
    let outcome = |target: &str, class: &str, result: &str| TestOutcome {
        target: target.to_owned(),
        cases: vec![TestCase {
            classname: Some(class.to_owned()),
            outcome: result.to_owned(),
            ..TestCase::default()
        }],
        ..TestOutcome::default()
    };
    for (target, class, result, expected) in [
        ("//app:t", "org.app.ReadsTest", "failed", true),
        ("@@//app:t", "org.app.ReadsTest$Inner", "error", true),
        ("//app:t", "org.app.ReadsTest", "passed", false),
        ("//app:t", "org.app.LoadsTest", "failed", false),
        ("//app:t", "org.app.Missing", "failed", false),
        ("@@other//app:t", "org.app.ReadsTest", "failed", false),
    ] {
        let next = super::failure_next(root, &[outcome(target, class, result)]).expect("read");
        assert_eq!(
            next.is_some_and(|next| next.contains("`app/ReadsTest.java`")),
            expected,
            "{target} {class} {result}"
        );
    }
}

#[test]
fn a_failed_test_that_could_not_open_a_repository_file_gets_the_data_line() {
    let scratch = dx_test_scratch::tempdir("missing-data");
    let root = scratch.path();
    dx_test_scratch::write_file(root, "app/BUILD.bazel", "");
    dx_test_scratch::write_file(root, "app/key.pem", "");
    dx_test_scratch::write_file(root, "certs/BUILD.bazel", "");
    dx_test_scratch::write_file(root, "certs/deep/root.pem", "");
    let local = "`data = [\"key.pem\"]` to //app:t";
    let other = "`data = [\"//certs:deep/root.pem\"]` to //app:t";
    let python = "E   FileNotFoundError: [Errno 2] No such file or directory: ";
    let node = "Error: ENOENT: no such file or directory, open ";
    for (log, expected) in [
        (format!("{python}'app/key.pem'"), Some(local)),
        (format!("{python}'key.pem'"), Some(local)),
        (
            format!("{python}'/x/t.runfiles/_main/certs/deep/root.pem'"),
            Some(other),
        ),
        (
            format!("{node}'/x/execroot/_main/app/key.pem'"),
            Some(local),
        ),
        (
            format!("{node}'C:\\\\x\\\\t.runfiles\\\\_main\\\\app\\\\key.pem'"),
            Some(local),
        ),
        (format!("{python}'app/absent.pem'"), None),
        (format!("{python}'/etc/app/key.pem'"), None),
        (format!("{python}'app'"), None),
        ("key.pem: No such file".to_owned(), None),
    ] {
        let outcome = TestOutcome {
            target: "//app:t".to_owned(),
            log_tail: Some(log.clone()),
            ..TestOutcome::default()
        };
        let next = super::failure_next(root, &[outcome]).expect("read");
        match expected {
            Some(entry) => assert!(
                next.clone().is_some_and(|next| next.contains(entry)),
                "{log}: {next:?}"
            ),
            None => assert_eq!(next, None, "{log}"),
        }
    }
}
