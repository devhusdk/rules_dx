use std::io::{self, BufReader, ErrorKind, Read};

use super::{
    Output, after_undecodable, bep, out_path, out_uri, outputs, test_result,
    test_result_with_identity,
};
use crate::BepError;
use crate::test_outputs::{TestResultRecord, collect_test_events};

#[test]
fn outputs_sort_results_and_keep_file_order() {
    let stream = [
        test_result(
            "//z:t",
            &[
                ("test.xml", out_uri("z/test.xml").as_str()),
                ("test.log", out_uri("z/test.log").as_str()),
            ],
        ),
        r#"{"id":{"targetCompleted":{"label":"//z:t"}},"completed":{"success":true}}"#.to_owned(),
        test_result("//a:t", &[("test.xml", out_uri("a/test.xml").as_str())]),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || None).expect("collect");
    assert_eq!(
        got,
        vec![
            Output {
                label: "//a:t".to_owned(),
                name: "test.xml".to_owned(),
                exec_path: out_path("a/test.xml"),
                run: 1,
                shard: 1,
                attempt: 1,
            },
            Output {
                label: "//z:t".to_owned(),
                name: "test.xml".to_owned(),
                exec_path: out_path("z/test.xml"),
                run: 1,
                shard: 1,
                attempt: 1,
            },
            Output {
                label: "//z:t".to_owned(),
                name: "test.log".to_owned(),
                exec_path: out_path("z/test.log"),
                run: 1,
                shard: 1,
                attempt: 1,
            },
        ]
    );
}

#[test]
fn outputs_capture_run_shard_attempt() {
    let stream = [
        test_result_with_identity("//a:t", 2, 3, 4, &[("test.xml", out_uri("a.xml").as_str())]),
        test_result_with_identity("//a:t", 1, 1, 2, &[("test.xml", out_uri("b.xml").as_str())]),
        test_result_with_identity("//a:t", 1, 1, 1, &[("test.xml", out_uri("c.xml").as_str())]),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || None).expect("collect");
    assert_eq!(
        got.iter()
            .map(|output| (output.run, output.shard, output.attempt))
            .collect::<Vec<_>>(),
        vec![(1, 1, 1), (1, 1, 2), (2, 3, 4)],
        "records sort by run, shard, then attempt"
    );
    assert_eq!(got[0].exec_path, out_path("c.xml"));
    assert_eq!(got[2].exec_path, out_path("a.xml"));
}

#[test]
fn outputs_default_missing_identity_to_one() {
    let stream = format!(
        r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"status":"PASSED","testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
        out_uri("a.xml")
    );
    let got = outputs(bep(&stream), || None).expect("collect");
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].run, got[0].shard, got[0].attempt), (1, 1, 1));
}

#[test]
fn outputs_reject_non_positive_identity() {
    for field in ["run", "shard", "attempt"] {
        let zero = format!(
            r#"{{"id":{{"testResult":{{"label":"//a:t","{field}":-1}}}},"testResult":{{"status":"PASSED","testActionOutput":[{{"name":"test.xml","uri":"{}"}}]}}}}"#,
            out_uri("a.xml")
        );
        assert!(
            outputs(bep(&zero), || None).is_err(),
            "{field}=-1 must fail"
        );
    }
}

#[test]
fn outputs_without_entries_or_results_are_ignored() {
    let stream = [
        r#"{"id":{"progress":{}}}"#.to_owned(),
        test_result("//a:t", &[]),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || None).expect("collect");
    assert_eq!(got, Vec::<Output>::new());
}

#[test]
fn output_shape_failures_fail_collection() {
    let events = collect_test_events(after_undecodable(""), || None).expect("undecodable");
    assert_eq!(events.results, Vec::<TestResultRecord>::new());
    assert!(
        events
            .problem
            .is_some_and(|problem| problem.starts_with("event 1:"))
    );
    for stream in [
        r#"{"progress":{}}"#.to_owned(),
        r#"{"id":{"testResult":{}},"testResult":{"testActionOutput":[]}}"#.to_owned(),
        test_result("//a:t", &[("test.xml", "bytestream://remote/1")]),
        format!(
            r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"testActionOutput":[{{"uri":"{}"}}]}}}}"#,
            out_uri("a.xml")
        )
            ,
        r#"{"id":{"testResult":{"label":"//a:t"}},"testResult":{"testActionOutput":[{"name":"test.xml"}]}}"#
            .to_owned(),
    ] {
        assert!(
            outputs(bep(&stream), || None).is_err(),
            "must fail closed"
        );
    }
}

#[test]
fn output_malformed_reasons_carry_json_paths() {
    let cases = [
        (
            r#"{"id":{"testResult":{}},"testResult":{"testActionOutput":[]}}"#,
            "id.testResult.label",
            "test result without label",
        ),
        (
            r#"{"id":{"testResult":{"label":"//a:t","run":-1}},"testResult":{"testActionOutput":[]}}"#,
            "id.testResult.run",
            "must be a positive integer",
        ),
        (
            r#"{"id":{"testResult":{"label":"//a:t","shard":-2}},"testResult":{"testActionOutput":[]}}"#,
            "id.testResult.shard",
            "must be a positive integer",
        ),
        (
            r#"{"id":{"testResult":{"label":"//a:t","attempt":-2147483648}},"testResult":{"testActionOutput":[]}}"#,
            "id.testResult.attempt",
            "must be a positive integer",
        ),
        (
            &format!(
                r#"{{"id":{{"testResult":{{"label":"//a:t"}}}},"testResult":{{"testActionOutput":[{{"uri":"{}"}}]}}}}"#,
                out_uri("a.xml")
            ),
            "testResult.testActionOutput[0].name",
            "without name",
        ),
        (
            r#"{"id":{"testResult":{"label":"//a:t"}},"testResult":{"testActionOutput":[{"name":"test.xml"}]}}"#,
            "testResult.testActionOutput[0].uri",
            "without uri",
        ),
    ];
    for (stream, path, wording) in cases {
        let err = outputs(bep(stream), || None).expect_err("must fail closed");
        // LCOV_EXCL_START - reason: failure arm of a test assertion, issue: 8104
        let BepError::MalformedEvent { event, reason } = err else {
            panic!("want MalformedEvent, got {err:?}");
        };
        // LCOV_EXCL_STOP - reason: end failure arm of a test assertion, issue: 8104
        assert_eq!(event, 1);
        assert!(
            reason.contains(path),
            "reason {reason:?} must name JSON path {path}"
        );
        assert!(
            reason.contains(wording),
            "reason {reason:?} must keep wording {wording:?}"
        );
    }
}

#[test]
fn outputs_unreadable_stream_fails() {
    struct FailRead;
    impl Read for FailRead {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(ErrorKind::BrokenPipe, "boom"))
        }
    }
    let _error = outputs(BufReader::new(FailRead), || None).unwrap_err();
}
