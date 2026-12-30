use super::test_reports_shared_tests::{
    MINIMAL_LCOV, MINIMAL_TEST_XML, infrastructure_detail, junit_file, missing_uri,
    missing_uri_error, suite_names,
};
use super::test_support::{
    Harness, cut_off_bep, event, event_codes, events_of_kind, json_events, next_steps,
    stderr_diagnostics, test_result_line, write_bep_artifact,
};
use dx_error::code::ErrorCode;
use std::fs;

fn not_found(harness: &Harness) -> String {
    fs::read(harness.temp.join("absent"))
        .expect_err("an absent file")
        .to_string()
}

#[test]
fn unreadable_bep_is_operational() {
    let mut harness = Harness::new("test-nobep");
    harness.skip_bep = true;
    let (code, _, err) = harness.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        err,
        format!(
            "dx: unreadable_bep: failed to read build events: {}\n{}\nnext: results are incomplete; run the command again.\n",
            not_found(&harness),
            ErrorCode::UnreadableBep.explanation()
        )
    );
}

#[test]
fn invalid_bep_is_operational() {
    let harness = Harness {
        bep_tail: dx_bep_testing::UNDECODABLE_FRAME.to_vec(),
        raw_bep: Some(Vec::new()),
        ..Harness::new("test-badbep")
    };
    let (code, _, err) = harness.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        err,
        format!(
            "dx: invalid_bep: invalid build events: event 1: undecodable event: failed to decode Protobuf message: invalid varint\n{}\nnext: results are incomplete; run the command again.\n",
            ErrorCode::InvalidBep.explanation()
        )
    );
}

#[test]
fn missing_bep_keeps_bazel_code() {
    let mut harness = Harness::new("test-nobep-failed");
    harness.skip_bep = true;
    harness.bazel_code = 2i32;
    let (code, out, _) = harness.run(&[
        "test",
        "--output=json",
        "--report=results=r.json",
        "--report=junit=j.xml",
    ]);
    assert_eq!(code, 2i32, "{out}");
    let events = json_events(&out);
    assert!(
        events_of_kind(&events, "notice")
            .iter()
            .any(|event| event["code"] == "build_events_incomplete"),
        "{out}"
    );
    let errors: Vec<_> = events_of_kind(&events, "error")
        .into_iter()
        .map(|event| event["code"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(errors, ["incomplete_results", "bazel_failed"], "{out}");
    assert_eq!(
        event_codes(&events),
        [
            "build_events_incomplete",
            "incomplete_results",
            "bazel_failed"
        ],
        "{out}"
    );
    assert_eq!(
        event(&events, "command_finished")["exit_code"],
        serde_json::json!(2i32)
    );
    let document: serde_json::Value = serde_json::from_slice(
        &fs::read(harness.workspace.join("r.json")).expect("results report"),
    )
    .expect("results json");
    assert_eq!(document["exit_code"], serde_json::json!(2i32));
    assert_eq!(document["complete"], serde_json::json!(false));
    assert_eq!(document["results"], serde_json::json!([]));
    let junit = junit_file(&harness, "j.xml");
    assert_eq!(suite_names(&junit), ["dx.infrastructure"]);
    assert_eq!(
        infrastructure_detail(&junit),
        format!("build events are unavailable: {}", not_found(&harness))
    );
}

#[test]
fn cut_off_bep_keeps_bazel_code_and_results() {
    let harness = Harness::new("test-cutbep-failed");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_91 = Harness {
        bazel_code: 37,
        bep_tail: cut_off_bep(&test_result_line("//b:t", &[])),
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        unterminated_bep: true,
        ..harness
    };
    let (code, out, _) = harness_91.run(&[
        "test",
        "--output=json",
        "--report=results=r.json",
        "--report=junit=j.xml",
    ]);
    assert_eq!(code, 37i32, "{out}");
    let events = json_events(&out);
    assert_eq!(
        event_codes(&events),
        [
            "build_events_incomplete",
            "incomplete_results",
            "server_crashed"
        ],
        "{out}"
    );
    let incomplete = events_of_kind(&events, "error")
        .into_iter()
        .find(|event| event["code"] == "incomplete_results")
        .expect("incomplete_results");
    assert_eq!(
        incomplete["message"],
        "2 missing or invalid results: build events end early: event 2: cut off after 20 of 21 bytes",
        "{out}"
    );
    let document: serde_json::Value = serde_json::from_slice(
        &fs::read(harness_91.workspace.join("r.json")).expect("results report"),
    )
    .expect("results json");
    assert_eq!(document["exit_code"], serde_json::json!(37i32));
    assert_eq!(document["complete"], serde_json::json!(false));
    let results = document["results"].as_array().expect("results");
    assert_eq!(results.len(), 1, "{document}");
    assert_eq!(results[0]["target"], serde_json::json!("//a:t"));
    let junit = junit_file(&harness_91, "j.xml");
    assert_eq!(suite_names(&junit), ["//a:t", "dx.infrastructure"]);
}

#[test]
fn cut_off_bep_with_bazel_success_is_operational() {
    let harness = Harness::new("test-cutbep-passed");
    let uri = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_90 = Harness {
        bep_tail: cut_off_bep(&test_result_line("//b:t", &[])),
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        unterminated_bep: true,
        ..harness
    };
    let (code, _, err) = harness_90.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        err,
        format!(
            "dx: invalid_bep: invalid build events: event 2: cut off after 20 of 21 bytes\n{}\nnext: results are incomplete; run the command again.\n",
            ErrorCode::InvalidBep.explanation()
        )
    );
}

#[test]
fn coverage_missing_bep_keeps_bazel_code() {
    let mut harness = Harness::coverage("cov-nobep-failed", MINIMAL_LCOV.as_bytes());
    harness.skip_bep = true;
    harness.bazel_code = 2i32;
    let (code, _, err) = harness.run(&["coverage", "--output=text"]);
    assert_eq!(code, 2i32, "{err}");
    let reason = not_found(&harness);
    assert_eq!(
        stderr_diagnostics(&err),
        [
            (
                "build_events_incomplete",
                format!("build failures are unknown: {reason}").as_str()
            ),
            (
                "incomplete_results",
                format!("build events are unavailable: {reason}").as_str()
            ),
        ]
    );
}

#[test]
fn ignores_non_xml_entries() {
    let harness = Harness::new("test-ignore-log");
    let xml = write_bep_artifact(&harness, "ok.xml", MINIMAL_TEST_XML.as_bytes());
    fs::write(harness.temp.join("ok.log"), b"log").expect("log");
    let log_uri = format!("file://{}", harness.temp.join("ok.log").display());
    let harness_89 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[
                (String::from("test.log"), log_uri),
                (String::from("test.xml"), xml),
            ],
        )]),
        ..harness
    };
    let (code, _, _) = harness_89.run(&["test", "--output=text"]);
    assert_eq!(code, 0i32);
}

#[test]
fn unreadable_artifact_is_incomplete() {
    let harness = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), missing_uri("a.xml"))],
        )]),
        ..Harness::new("test-unreadable")
    };
    let (code, _, err) = harness.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "incomplete_results",
            format!(
                "unreadable test.xml for //a:t (run 1, shard 1, attempt 1) at a.xml: {}",
                missing_uri_error("a.xml")
            )
            .as_str()
        )]
    );
}

#[test]
fn missing_results_fail_whatever_their_share_when_bazel_passed() {
    for (present, missing) in [(6u32, 2u32), (2u32, 5u32)] {
        let harness = Harness::new(&format!("test-{missing}-missing"));
        let mut lines: Vec<String> = (0..present)
            .map(|index| {
                let uri = write_bep_artifact(
                    &harness,
                    &format!("ok-{index}.xml"),
                    MINIMAL_TEST_XML.as_bytes(),
                );
                test_result_line(
                    &format!("//a:ok{index}"),
                    &[(String::from("test.xml"), uri)],
                )
            })
            .collect();
        lines.extend((0..missing).map(|index| {
            test_result_line(
                &format!("//a:missing{index}"),
                &[(
                    String::from("test.xml"),
                    missing_uri(&format!("absent{index}.xml")),
                )],
            )
        }));
        let harness_88 = Harness {
            raw_bep: Some(lines),
            ..harness
        };
        let (code, _, err) = harness_88.run(&["test", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        assert_eq!(
            stderr_diagnostics(&err),
            [(
                "incomplete_results",
                format!(
                    "{missing} missing or invalid results: unreadable test.xml for //a:missing0 (run 1, shard 1, attempt 1) at absent0.xml: {}",
                    missing_uri_error("absent0.xml")
                )
                .as_str()
            )]
        );
    }
}

#[test]
fn one_missing_and_one_invalid_xml_fails_when_bazel_passed() {
    let harness = Harness::new("test-mixed-two");
    let raw = (0i32..6i32)
        .map(|index| {
            test_result_line(
                &format!("//a:ok{index}"),
                &[(
                    String::from("test.xml"),
                    write_bep_artifact(
                        &harness,
                        &format!("ok4-{index}.xml"),
                        MINIMAL_TEST_XML.as_bytes(),
                    ),
                )],
            )
        })
        .collect::<Vec<_>>();
    let mut lines = raw;
    lines.push(test_result_line(
        "//a:bad",
        &[(
            String::from("test.xml"),
            write_bep_artifact(&harness, "bad2.xml", b"not xml"),
        )],
    ));
    lines.push(test_result_line(
        "//a:missing",
        &[(String::from("test.xml"), missing_uri("missing5.xml"))],
    ));
    let harness_86 = Harness {
        raw_bep: Some(lines),
        ..harness
    };
    let (code, _, err) = harness_86.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "incomplete_results",
            "2 missing or invalid results: invalid test.xml for //a:bad (run 1, shard 1, attempt 1) at bad2.xml: invalid Bazel test XML artifact: test XML has no elements"
        )]
    );
}

#[test]
fn single_missing_xml_fails_when_bazel_failed() {
    let harness = Harness::new("test-partial-bazelfail");
    let uri = write_bep_artifact(&harness, "ok2.xml", MINIMAL_TEST_XML.as_bytes());
    let harness_85 = Harness {
        bazel_code: 1,
        raw_bep: Some(vec![
            test_result_line("//a:ok", &[(String::from("test.xml"), uri)]),
            test_result_line(
                "//a:missing",
                &[(String::from("test.xml"), missing_uri("missing2.xml"))],
            ),
        ]),
        ..harness
    };
    let (code, _, err) = harness_85.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "incomplete_results",
            format!(
                "unreadable test.xml for //a:missing (run 1, shard 1, attempt 1) at missing2.xml: {}",
                missing_uri_error("missing2.xml")
            )
            .as_str()
        )]
    );
}

#[test]
fn invalid_xml_is_incomplete() {
    let harness = Harness::new("test-badxml");
    let uri = write_bep_artifact(&harness, "bad.xml", b"not xml");
    let harness_84 = Harness {
        raw_bep: Some(vec![test_result_line(
            "//a:t",
            &[(String::from("test.xml"), uri)],
        )]),
        ..harness
    };
    let (code, _, err) = harness_84.run(&["test", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "incomplete_results",
            "invalid test.xml for //a:t (run 1, shard 1, attempt 1) at bad.xml: invalid Bazel test XML artifact: test XML has no elements"
        )]
    );
    assert_eq!(next_steps(&err).len(), 1, "{err}");
}

#[test]
fn an_empty_xml_of_a_test_that_did_not_pass_is_its_failure() {
    for (status, complete) in [("TIMEOUT", true), ("FAILED", true), ("PASSED", false)] {
        let harness = Harness::new("test-empty-xml");
        let uri = write_bep_artifact(&harness, "empty.xml", b"");
        let line =
            test_result_line("//a:t", &[(String::from("test.xml"), uri)]).replace("PASSED", status);
        let harness_1 = Harness {
            bazel_code: if status == "PASSED" { 0 } else { 3 },
            raw_bep: Some(vec![line]),
            ..harness
        };
        let (code, _, err) = harness_1.run(&["test", "--output=text"]);
        assert_ne!(code, 0i32, "{status} {err}");
        let incomplete = stderr_diagnostics(&err)
            .iter()
            .any(|(name, _)| *name == "incomplete_results");
        assert_eq!(incomplete, !complete, "{status} {err}");
    }
}
