use super::delivery_sink::{Fault, Sink};
use super::test_support::*;
use io::ErrorKind;
use std::fs;
use std::io;

fn harness(name: &str, fixable: bool) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    let replacements = if fixable {
        vec![harness.replacement(b"y")]
    } else {
        vec![]
    };
    let result = harness.valid_result(vec![Harness::diagnostic("unused", fixable)], replacements);
    harness.results.insert("//test:corpus".to_owned(), result);
    harness
}

fn clean(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    let result = harness.valid_result(vec![], vec![]);
    harness.results.insert("//test:corpus".to_owned(), result);
    harness
}

fn run(harness: &Harness, words: &[&str], sink: &mut Sink) -> (i32, String) {
    let inv = invocation(words);
    let runner = harness.runner();
    let mut err = Vec::new();
    let code = harness.run_streams(&inv, &runner, sink, &mut err);
    (code, String::from_utf8(err).expect("stderr"))
}

fn source(harness: &Harness) -> Vec<u8> {
    fs::read(harness.workspace.join("src/a.py")).expect("source")
}

fn launches(harness: &Harness) -> usize {
    harness.seen_env.borrow().len()
}

const KINDS: [(io::ErrorKind, i32); 2] = [
    (ErrorKind::BrokenPipe, 141),
    (ErrorKind::PermissionDenied, 1),
];

#[test]
fn a_failed_start_event_starts_no_child_and_no_mutation() {
    for command in ["lint", "format"] {
        for (kind, want) in KINDS {
            let harness_value = harness("q-start-fails", true);
            let mut sink = Sink::new(Fault::WriteFails(kind), 1);
            let (code, _) = run(
                &harness_value,
                &[command, "--apply", "--output=json"],
                &mut sink,
            );
            assert_eq!(code, want, "{command} {kind:?}");
            assert_eq!(launches(&harness_value), 0, "{command} {kind:?}");
            assert_eq!(source(&harness_value), b"x = 1\n", "{command} {kind:?}");
            assert!(sink.bytes.is_empty(), "{:?}", sink.bytes);
        }
    }
}

#[test]
fn a_failed_text_summary_starts_no_child_and_no_mutation() {
    for (kind, want) in KINDS {
        let harness_value = harness("q-summary-fails", true);
        let mut sink = Sink::new(Fault::WriteFails(kind), 1);
        let (code, _) = run(
            &harness_value,
            &["format", "--apply", "--output=text"],
            &mut sink,
        );
        assert_eq!(code, want, "{kind:?}");
        assert_eq!(launches(&harness_value), 0);
        assert_eq!(source(&harness_value), b"x = 1\n");
    }
}

#[test]
fn a_failure_on_the_last_event_never_returns_success() {
    let head = clean("q-last-count");
    let mut full = Sink::new(Fault::None, 0);
    let (code, _) = run(&head, &["lint", "--output=json"], &mut full);
    assert_eq!(code, 0);
    let total = full.names().len();
    assert_eq!(
        full.names().last().map(String::as_str),
        Some("command_finished")
    );
    for (kind, want) in KINDS {
        let head = clean("q-last-fails");
        let mut sink = Sink::new(Fault::WriteFails(kind), total);
        let (code, _) = run(&head, &["lint", "--output=json"], &mut sink);
        assert_eq!(code, want, "{kind:?}");
        assert_eq!(sink.names().len(), total - 1);
        assert!(!sink.text().contains("command_finished"));
    }
}

#[test]
fn a_flush_failure_never_returns_success() {
    for (kind, want) in KINDS {
        let head = clean("q-flush-fails");
        let mut sink = Sink::new(Fault::FlushFails(kind), 0);
        let (code, _) = run(&head, &["lint", "--output=json"], &mut sink);
        assert_eq!(code, want, "{kind:?}");
        assert_eq!(
            sink.names().last().map(String::as_str),
            Some("command_finished")
        );
    }
}

#[test]
fn a_failed_finding_record_ends_the_stream_without_a_terminal_event() {
    for (kind, want) in KINDS {
        let harness_value = harness("q-finding-fails", true);
        let mut sink = Sink::new(Fault::WriteFails(kind), 2);
        let (code, _) = run(
            &harness_value,
            &["lint", "--apply", "--output=json"],
            &mut sink,
        );
        assert_eq!(code, want, "{kind:?}");
        assert_eq!(sink.names(), ["command_started"]);
        assert_eq!(launches(&harness_value), 1, "no second child");
    }
}

#[test]
fn a_failed_text_finding_never_returns_success() {
    for (kind, want) in KINDS {
        let harness_value = harness("q-text-finding-fails", false);
        let mut sink = Sink::new(Fault::WriteFails(kind), 2);
        let (code, _) = run(&harness_value, &["lint", "--output=text"], &mut sink);
        assert_eq!(code, want, "{kind:?}");
    }
}

#[test]
fn a_failed_diff_never_returns_success() {
    for (kind, want) in KINDS {
        let harness_value = harness("q-diff-fails", true);
        let mut sink = Sink::new(Fault::WriteFails(kind), 1);
        let (code, _) = run(&harness_value, &["format", "--diff"], &mut sink);
        assert_eq!(code, want, "{kind:?}");
        assert!(sink.bytes.is_empty(), "{:?}", sink.bytes);
        assert_eq!(source(&harness_value), b"x = 1\n");
    }
}

#[test]
fn partial_writes_deliver_every_event_whole() {
    let head = clean("q-partial");
    let mut sink = Sink::new(Fault::OneByteWrites, 0);
    let (code, _) = run(&head, &["lint", "--output=json"], &mut sink);
    assert_eq!(code, 0);
    assert_eq!(
        sink.names().first().map(String::as_str),
        Some("command_started")
    );
    assert_eq!(
        sink.names().last().map(String::as_str),
        Some("command_finished")
    );
}

#[test]
fn partial_writes_deliver_the_whole_diff() {
    let harness_value = harness("q-partial-diff", true);
    let mut whole = Sink::new(Fault::None, 0);
    let (want, _) = run(&harness_value, &["format", "--diff"], &mut whole);
    let harness_value = harness("q-partial-diff-bytes", true);
    let mut sink = Sink::new(Fault::OneByteWrites, 0);
    let (code, _) = run(&harness_value, &["format", "--diff"], &mut sink);
    assert_eq!(code, want);
    assert_eq!(sink.bytes, whole.bytes);
    assert!(!sink.bytes.is_empty(), "expected non-empty");
}

#[test]
fn a_stdout_report_owns_stdout() {
    let harness_value = harness("q-report-owner", false);
    let mut sink = Sink::new(Fault::OneByteWrites, 0);
    let (_, err) = run(
        &harness_value,
        &["lint", "--output=text", "--report=sarif=-"],
        &mut sink,
    );
    let document: serde_json::Value = serde_json::from_slice(&sink.bytes).expect("only SARIF");
    assert!(document.get("runs").is_some());
    assert!(err.contains("unused"), "{err}");
}

#[test]
fn a_failed_stdout_report_never_returns_success() {
    for (kind, want) in KINDS {
        let head = clean("q-report-fails");
        let mut sink = Sink::new(Fault::WriteFails(kind), 1);
        let (code, _) = run(
            &head,
            &["lint", "--output=text", "--report=sarif=-"],
            &mut sink,
        );
        assert_eq!(code, want, "{kind:?}");
    }
}

#[test]
fn a_report_file_still_lands_beside_clean_output() {
    let harness_value = harness("q-report-file", false);
    let mut sink = Sink::new(Fault::None, 0);
    let (code, _) = run(
        &harness_value,
        &["lint", "--output=json", "--report=sarif=out.sarif"],
        &mut sink,
    );
    assert_eq!(code, 1);
    assert!(harness_value.workspace.join("out.sarif").exists());
    assert!(sink.names().contains(&"report".to_owned()));
}

#[test]
#[cfg(any(unix, windows))]
fn closed_pipe_starts_nothing() {
    let mut writer = closed_pipe();
    let harness_value = harness("q-closed-pipe", true);
    let inv = invocation(&["format", "--apply", "--output=json"]);
    let runner = harness_value.runner();
    let code = harness_value.run_streams(&inv, &runner, &mut writer, &mut Vec::new());
    assert_eq!(code, 141);
    assert_eq!(launches(&harness_value), 0);
    assert_eq!(source(&harness_value), b"x = 1\n");
}
