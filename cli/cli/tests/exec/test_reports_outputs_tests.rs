use super::test_reports_shared_tests::MINIMAL_TEST_XML;
use super::test_support::{
    Harness, TestResultArgs, event, event_codes, events_of_kind, finished_event, json_events,
    test_result_full_line, test_result_identity_line, test_result_line, test_summary_line,
    write_bep_artifact,
};
use dx_plan::args;
use dx_plan::args::ArgsError;
use std::fs;

#[test]
fn report_write_failure_is_operational() {
    let harness = Harness::new("test-writefail");
    let uri = write_bep_artifact(&harness, "w.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_65 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_65.run(&[
        "test",
        "--output=text",
        "--report=junit=missing-dir/out.xml",
    ]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("report_failed"), "{err}");
}

#[test]
fn report_json_emits_report_event() {
    let harness = Harness::new("test-jsonrep");
    let uri = write_bep_artifact(&harness, "j.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_64 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_64.run(&["test", "--output=json", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    let junit: Vec<_> = events_of_kind(&events, "report")
        .into_iter()
        .filter(|report| report["format"] == "junit")
        .collect();
    assert_eq!(junit.len(), 1, "{out}");
    assert_eq!(junit[0]["path"], serde_json::json!("out.xml"), "{out}");
    assert_eq!(
        event(&events, "command_finished")["exit_code"],
        serde_json::json!(0i32)
    );
}

#[test]
fn rejects_diff_output_at_parse() {
    let err = args::parse(
        &["test", "--diff", "--report=junit=out.xml"]
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
    )
    .expect_err("diff rejected");
    assert_eq!(
        err,
        ArgsError::UnsupportedOption {
            command: "test",
            option: "--diff".to_owned(),
        }
    );
}

#[test]
fn incomplete_json_reports_incomplete_event() {
    let harness = Harness {
        raw_bep: Some(vec![String::from(
            "{\"id\": {\"testResult\": {\"label\": \"//a:t\"}}, \"testResult\": {\"status\": \"PASSED\"}}",
        )]),
        ..Harness::new("test-incjson")
    };
    let (code, out, _) = harness.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    assert!(
        event_codes(&events).contains(&"incomplete_results"),
        "{out}"
    );
    assert_eq!(finished_event(&events)["exit_code"], 1i32, "{out}");
}

#[test]
fn coverage_lcov_without_trailing_newline_gets_newline() {
    let harness = Harness::new("cov-nonl");
    let raw = b"SF:src/a.py\nDA:1,1\nend_of_record";
    let uri = write_bep_artifact(&harness, "nonl.dat", raw);
    let harness_63 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.lcov"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_63.run(&["coverage", "--output=text", "--report=lcov=out.lcov"]);
    assert_eq!(code, 0i32, "{out}");
    let document = fs::read(harness_63.workspace.join("out.lcov")).expect("lcov");
    assert!(document.ends_with(b"\n"), "{document:?}");
}

#[test]
fn coverage_render_failure_json_reports_error_event() {
    let harness = Harness::new("cov-render-json");
    let xml = write_bep_artifact(&harness, "x.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_62 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), xml)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_62.run(&["coverage", "--output=json", "--report=lcov=out.lcov"]);
    assert_eq!(code, 1i32, "{out}");
    assert!(
        event_codes(&json_events(&out)).contains(&"report_failed"),
        "{out}"
    );
}

#[test]
fn report_write_failure_json_reports_error_event() {
    let harness = Harness::new("test-writefail-json");
    let uri = write_bep_artifact(&harness, "w2.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_61 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, _) = harness_61.run(&[
        "test",
        "--output=json",
        "--report=junit=missing-dir/out.xml",
    ]);
    assert_eq!(code, 1i32, "{out}");
    assert!(
        event_codes(&json_events(&out)).contains(&"report_failed"),
        "{out}"
    );
}

#[test]
fn file_outputs_skip_bazel_info() {
    let harness = Harness::new("test-file-no-info");
    let uri = write_bep_artifact(&harness, "test.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_60 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, err) = harness_60.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let document = fs::read(harness_60.workspace.join("out.xml")).expect("junit");
    let text = String::from_utf8(document).expect("utf8");
    assert!(text.contains("tests=\"1\""), "{text}");
    assert!(harness_60.query.info_calls.borrow().is_empty());
}

#[test]
fn bytestream_outputs_resolve_through_info_testlogs() {
    let harness = Harness::new("test-info-roots");
    let testlogs = harness.temp.join("testlogs");
    harness.query.script_info(&format!(
        "bazel-testlogs: {}\nexecution_root: {}\nignored: {}\n",
        testlogs.display(),
        harness.temp.join("execroot").display(),
        harness.temp.display(),
    ));
    let root = testlogs.join("a").join("t");
    fs::create_dir_all(&root).expect("testlogs dir");
    fs::write(root.join("test.xml"), MINIMAL_TEST_XML).expect("test.xml");
    let harness_59 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(
                String::from("test.xml"),
                "bytestream://remote.buildbuddy.io/blobs/abc/10".to_owned(),
            )],
        )]),
        ..harness
    };
    let (code, out, err) = harness_59.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let document = fs::read(harness_59.workspace.join("out.xml")).expect("junit");
    let text = String::from_utf8(document).expect("utf8");
    assert!(text.contains("tests=\"1\""), "{text}");
    let calls = harness_59.query.info_calls.borrow();
    assert_eq!(calls.len(), 1, "one bazel info run per report run");
    let argv = &calls[0];
    assert!(argv.contains(&"info".to_owned()), "{argv:?}");
    assert!(argv.contains(&"bazel-testlogs".to_owned()), "{argv:?}");
    assert!(argv.contains(&"execution_root".to_owned()), "{argv:?}");
    assert!(argv.contains(&"output_path".to_owned()), "{argv:?}");
    assert!(
        argv.contains(&"--config=dx_build_dev".to_owned()),
        "the test profile reaches info: {argv:?}"
    );
    assert!(
        harness_59.query.calls.borrow().is_empty(),
        "info must not consume query outputs"
    );
}

#[test]
fn bytestream_outputs_resolve_through_configuration_mnemonic() {
    let harness = Harness::new("test-info-mnemonic");
    let out = harness.temp.join("out");
    harness.query.script_info(&format!(
        "bazel-testlogs: {}\nexecution_root: {}\noutput_path: {}\n",
        out.join("k8-fastbuild").join("testlogs").display(),
        harness.temp.join("execroot").display(),
        out.display(),
    ));
    let root = out
        .join("k8-fastbuild-ST-x")
        .join("testlogs")
        .join("a")
        .join("t");
    fs::create_dir_all(&root).expect("testlogs dir");
    fs::write(root.join("test.xml"), MINIMAL_TEST_XML).expect("test.xml");
    let configuration = serde_json::json!({
        "id": {"configuration": {"id": "cfgST"}},
        "configuration": {"mnemonic": "k8-fastbuild-ST-x"},
    })
    .to_string();
    let harness_58 = Harness {
        raw_bep: Some(vec![
            configuration,
            test_result_full_line(&TestResultArgs {
                label: "//a:t",
                run: 1,
                shard: 1,
                attempt: 1,
                status: "PASSED",
                configuration: Some("cfgST"),
                cached: None,
                duration_millis: None,
                entries: &[(
                    String::from("test.xml"),
                    "bytestream://remote.buildbuddy.io/blobs/abc/10".to_owned(),
                )],
            }),
        ]),
        ..harness
    };
    let (code, out_6, err) = harness_58.run(&["test", "--output=json", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out_6}{err}");
    assert!(
        !event_codes(&json_events(&out_6)).contains(&"incomplete_results"),
        "{out_6}"
    );
    let document = fs::read(harness_58.workspace.join("out.xml")).expect("junit");
    let text = String::from_utf8(document).expect("utf8");
    assert!(text.contains("tests=\"1\""), "{text}");
}

#[test]
fn info_carries_startup_options_before_the_verb() {
    let harness = Harness::new("test-info-startup");
    let testlogs = harness.temp.join("testlogs");
    harness.query.script_info(&format!(
        "bazel-testlogs: {}\nexecution_root: {}\n",
        testlogs.display(),
        harness.temp.join("execroot").display(),
    ));
    let root = testlogs.join("a").join("t");
    fs::create_dir_all(&root).expect("testlogs dir");
    fs::write(root.join("test.xml"), MINIMAL_TEST_XML).expect("test.xml");
    let harness_57 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(
                String::from("test.xml"),
                "bytestream://remote.buildbuddy.io/blobs/abc/10".to_owned(),
            )],
        )]),
        ..harness
    };
    let (code, _, err) = harness_57.run(&[
        "test",
        "--bazel-startup-option=--output_base=/tmp/a",
        "--output=text",
    ]);
    assert_eq!(code, 0i32, "{err}");
    let calls = harness_57.query.info_calls.borrow();
    assert_eq!(calls.len(), 1, "one bazel info run per report run");
    let argv = &calls[0];
    let verb = argv.iter().position(|arg| arg == "info").expect("info");
    assert!(
        argv[..verb].contains(&"--output_base=/tmp/a".to_owned()),
        "{argv:?}"
    );
}

#[test]
fn sharded_and_retried_bytestream_outputs_keep_identity() {
    let harness = Harness::new("test-info-identity");
    let testlogs = harness.temp.join("testlogs");
    harness
        .query
        .script_info(&format!("bazel-testlogs: {}\n", testlogs.display()));
    let unit = testlogs.join("a").join("t");
    let attempts = unit.join("shard_1_of_2").join("test_attempts");
    fs::create_dir_all(&attempts).expect("attempt dir");
    fs::create_dir_all(unit.join("shard_2_of_2")).expect("shard dir");
    fs::write(attempts.join("attempt_1.xml"), MINIMAL_TEST_XML).expect("attempt xml");
    fs::write(unit.join("shard_1_of_2").join("test.xml"), MINIMAL_TEST_XML).expect("shard xml");
    fs::write(unit.join("shard_2_of_2").join("test.xml"), MINIMAL_TEST_XML).expect("shard xml");
    let entry = || {
        vec![(
            String::from("test.xml"),
            "bytestream://remote.buildbuddy.io/blobs/abc/10".to_owned(),
        )]
    };
    let harness_56 = Harness {
        raw_bep: Some(vec![
            test_summary_line("//a:t", 2),
            test_result_identity_line("//a:t", 1, 1, 1, &entry()),
            test_result_identity_line("//a:t", 1, 1, 2, &entry()),
            test_result_identity_line("//a:t", 1, 2, 1, &entry()),
        ]),
        ..harness
    };
    let (code, out, err) = harness_56.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let document = fs::read(harness_56.workspace.join("out.xml")).expect("junit");
    let text = String::from_utf8(document).expect("utf8");
    assert!(text.contains("tests=\"3\""), "{text}");
}

#[test]
fn two_runs_of_one_label_render_distinct_case_names() {
    let harness = Harness::new("test-junit-runs");
    let first = write_bep_artifact(&harness, "run1.xml", MINIMAL_TEST_XML.as_bytes());
    let second = write_bep_artifact(&harness, "run2.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_55 = Harness {
        raw_bep: Some(vec![
            test_result_identity_line("//a:t", 1, 1, 1, &[(String::from("test.xml"), first)]),
            test_result_identity_line("//a:t", 2, 1, 1, &[(String::from("test.xml"), second)]),
        ]),
        ..harness
    };
    let (code, out, err) = harness_55.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let text = fs::read_to_string(harness_55.workspace.join("out.xml")).expect("junit");
    assert!(
        text.contains(r#"<testcase name="passes [run=0]""#),
        "{text}"
    );
    assert!(
        text.contains(r#"<testcase name="passes [run=1]""#),
        "{text}"
    );
}

#[test]
fn invalid_utf8_test_xml_still_counts() {
    let harness = Harness::new("test-junit-lossy");
    let xml = b"<testsuites><testsuite name=\"s\"><testcase name=\"raw\"><system-out>\xff</system-out></testcase></testsuite></testsuites>";
    let uri = write_bep_artifact(&harness, "test.xml", xml);
    let harness_54 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, out, err) = harness_54.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        err.contains(
            "dx: warning: test.xml for //a:t (run 1, shard 1, attempt 1) has invalid UTF-8"
        ),
        "{err}"
    );
    let text = fs::read_to_string(harness_54.workspace.join("out.xml")).expect("junit");
    assert!(text.contains(r#"<testcase name="raw""#), "{text}");
}

#[test]
fn unreadable_bytestream_names_label_and_identity() {
    let harness = Harness::new("test-info-missing");
    harness.query.script_info(&format!(
        "bazel-testlogs: {}\n",
        harness.temp.join("testlogs").display()
    ));
    let harness_53 = Harness {
        raw_bep: Some(vec![test_result_identity_line(
            "//a:t",
            2,
            3,
            1,
            &[(
                String::from("test.xml"),
                "bytestream://remote.buildbuddy.io/blobs/abc/10".to_owned(),
            )],
        )]),
        ..harness
    };
    let (code, _, err) = harness_53.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("incomplete_results"), "{err}");
    assert!(
        err.contains("unreadable test.xml for //a:t (run 2, shard 3, attempt 1)"),
        "{err}"
    );
    assert!(
        err.contains("a/t/shard_3_of_3_run_2_of_2/test.xml"),
        "the stable path keeps package and identity: {err}"
    );
}

#[test]
fn workspace_fallback_survives_without_info() {
    let harness = Harness::new("test-no-info");
    let root = harness.workspace.join("bazel-testlogs").join("a").join("t");
    fs::create_dir_all(&root).expect("testlogs dir");
    fs::write(root.join("test.xml"), MINIMAL_TEST_XML).expect("test.xml");
    let harness_52 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(
                String::from("test.xml"),
                "bytestream://remote.buildbuddy.io/blobs/abc/10".to_owned(),
            )],
        )]),
        ..harness
    };
    let (code, out, err) = harness_52.run(&["test", "--output=text", "--report=junit=out.xml"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(harness_52.query.info_calls.borrow().len(), 1);
}
