use super::test_support::*;
use dx_bep::Foreign;
use dx_exec_reports::build_failures::{
    ReportedFailures, read_build_failures, report_build_failures, report_collected, report_unseen,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::io::Error;
use std::io::ErrorKind;
use std::io::Write;

const ERROR_LINE: &str = r#"{"$message_type":"diagnostic","message":"cannot find value `y` in this scope","code":{"code":"E0425","explanation":null},"level":"error","spans":[{"file_name":"app/src/main.rs","byte_start":30,"byte_end":31,"line_start":3,"line_end":3,"column_start":5,"column_end":6,"is_primary":true,"text":[],"label":"not found in this scope","suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"a local variable with a similar name exists: `x`","level":"help","spans":[{"file_name":"app/src/main.rs","line_start":3,"column_start":5,"is_primary":true,"label":null,"suggested_replacement":"x","suggestion_applicability":"MaybeIncorrect"}],"children":[]}],"rendered":null}"#;
const LINK_LINE: &str = r#"{"$message_type":"diagnostic","message":"linking with `cc` failed: exit status: 1","code":null,"level":"error","spans":[],"children":[],"rendered":null}"#;

struct BrokenPipe {
    writes: usize,
}

impl Write for BrokenPipe {
    fn flush(&mut self) -> io::Result<()> {
        Err(Error::from(ErrorKind::BrokenPipe))
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        if self.writes == 1 {
            return Ok(buf.len());
        }
        Err(Error::from(ErrorKind::BrokenPipe))
    }
}

fn with_bep(name: &str, bazel_code: i32, lines: Vec<String>) -> Harness {
    Harness {
        bazel_code,
        raw_bep: Some(lines),
        ..Harness::new(name)
    }
}

fn failures_of(out: &str) -> Vec<Value> {
    json_events(out)
        .into_iter()
        .filter(|event| event["event"] == "build_failure")
        .collect()
}

#[test]
fn a_rust_compile_error_names_the_action_and_its_diagnostics() {
    let harness = Harness::new("bf-compile");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let line = failed_action("//app:bin", "c1", "Rustc", "bazel-out/bin/app/bin", &uri);
    let harness_20 = with_bep("bf-compile", 1, vec![line]);
    let (code, out, _) = harness_20.run(&["build", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let failures = failures_of(&out);
    assert_eq!(failures.len(), 1, "{out}");
    let failure = &failures[0];
    assert_eq!(failure["stage"], "compilation");
    assert_eq!(failure["category"], "compile_failed");
    assert_eq!(failure["target"], "//app:bin");
    assert_eq!(failure["configuration"], "c1");
    assert_eq!(failure["tool"], "rustc");
    assert_eq!(failure["action"]["mnemonic"], "Rustc");
    assert_eq!(failure["action"]["exit_code"], 1i32);
    assert_eq!(failure["diagnostics"]["status"], "parsed");
    let item = &failure["diagnostics"]["items"][0];
    assert_eq!(item["code"], "E0425");
    assert_eq!(item["path"], "app/src/main.rs");
    assert_eq!(item["line"], 3i32);
    assert_eq!(item["column"], 5i32);
    let related = &item["related"];
    assert_eq!(related[0]["role"], "label");
    assert_eq!(related[0]["message"], "not found in this scope");
    assert_eq!(related[0]["line"], 3i32);
    assert_eq!(related[1]["role"], "help");
    assert_eq!(related[1]["replacement"], "x");
    assert_eq!(related[1]["applicability"], "MaybeIncorrect");
    assert!(!out.contains("hunter2"), "{out}");
    assert!(!out.contains("SECRET_TOKEN"), "{out}");
}

#[test]
fn a_cc_compile_error_reports_structured_diagnostics() {
    let harness = Harness::new("bf-cc");
    let uri = stderr_file(&harness, "e1", "src/a.c:3:5: error: 'x' undeclared\n");
    let line = failed_action("//app:lib", "c1", "CppCompile", "bazel-out/bin/a.o", &uri);
    let harness_19 = with_bep("bf-cc", 1, vec![line]);
    let (_, out, _) = harness_19.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures[0]["tool"], "cc", "{out}");
    assert_eq!(failures[0]["diagnostics"]["status"], "parsed");
    let first = &failures[0]["diagnostics"]["items"][0];
    assert_eq!(first["path"], "src/a.c", "{out}");
    assert_eq!(first["line"], 3i32);
    assert_eq!(first["column"], 5i32);
}

#[test]
fn a_javac_error_reports_structured_diagnostics() {
    let harness = Harness::new("bf-javac");
    let uri = stderr_file(&harness, "e1", "A.java:4: error: cannot find symbol\n");
    let line = failed_action("//app:lib", "c1", "Javac", "bazel-out/bin/a.jar", &uri);
    let harness_18 = with_bep("bf-javac", 1, vec![line]);
    let (_, out, _) = harness_18.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures[0]["tool"], "javac", "{out}");
    assert_eq!(failures[0]["diagnostics"]["status"], "parsed");
}

#[test]
fn a_failed_clippy_action_reads_rendered_rustc_errors() {
    let harness = Harness::new("bf-clippy");
    let uri = stderr_file(&harness, "e1", RENDERED_E0308);
    let line = failed_action(
        "//app:bin",
        "c1",
        "Clippy",
        "bazel-out/bin/app/bin.clippy",
        &uri,
    );
    let harness_17 = with_bep("bf-clippy", 1, vec![line]);
    let (_, out, _) = harness_17.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures.len(), 1, "{out}");
    assert_eq!(failures[0]["category"], "compile_failed");
    assert_eq!(failures[0]["tool"], "clippy");
    assert_eq!(failures[0]["diagnostics"]["status"], "parsed");
    let item = &failures[0]["diagnostics"]["items"][0];
    assert_eq!(item["severity"], "error");
    assert_eq!(item["code"], "E0308");
    assert_eq!(item["message"], "mismatched types");
    assert_eq!(item["path"], "app/src/main.rs");
    assert_eq!(item["line"], 4i32);
    assert_eq!(item["column"], 26i32);
    let related = &item["related"];
    assert_eq!(related[0]["role"], "label");
    assert_eq!(related[0]["message"], "expected `u32`, found `&str`");
    assert_eq!(related[0]["path"], "app/src/main.rs");
    assert_eq!(related[0]["line"], 4i32);
    assert!(related[0].get("column").is_none());
}

#[test]
fn a_failed_pipelined_metadata_action_is_a_rustc_compile_failure() {
    let harness = Harness::new("bf-rmeta");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let line = failed_action("//app:lib", "c1", "RustcMetadata", "out/lib.rmeta", &uri);
    let harness_16 = with_bep("bf-rmeta", 1, vec![line]);
    let (_, out, _) = harness_16.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures[0]["stage"], "compilation", "{out}");
    assert_eq!(failures[0]["category"], "compile_failed");
    assert_eq!(failures[0]["tool"], "rustc");
    assert_eq!(failures[0]["diagnostics"]["status"], "parsed");
}

#[test]
fn a_link_failure_is_not_a_compile_failure() {
    let harness = Harness::new("bf-link");
    let uri = stderr_file(&harness, "e1", &format!("{LINK_LINE}\n"));
    let line = failed_action("//app:bin", "c1", "Rustc", "bazel-out/bin/app/bin", &uri);
    let harness_15 = with_bep("bf-link", 1, vec![line]);
    let (_, out, _) = harness_15.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures[0]["stage"], "linking", "{out}");
    assert_eq!(failures[0]["category"], "link_failed");
    let items = failures[0]["diagnostics"]["items"]
        .as_array()
        .expect("items");
    assert!(
        items.iter().all(|item| item.get("related").is_none()),
        "{out}"
    );
}

#[test]
fn a_test_target_that_fails_to_build_emits_no_test_case() {
    let harness = Harness::new("bf-test-build");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let configured = json!({
        "id": {"targetConfigured": {"label": "//app:unit"}},
        "configured": {"targetKind": "rust_test rule", "testSize": "SMALL"},
    })
    .to_string();
    let action = failed_action("//app:unit", "c1", "Rustc", "bazel-out/bin/app/unit", &uri);
    let harness_14 = with_bep("bf-test-build", 1, vec![configured, action]);
    let (code, out, _) = harness_14.run(&["test", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let failures = failures_of(&out);
    assert_eq!(failures.len(), 1, "{out}");
    assert_eq!(failures[0]["target_kind"], "test");
    assert_eq!(failures[0]["stage"], "compilation");
    let events = json_events(&out);
    assert!(events_of_kind(&events, "test_outcome").is_empty(), "{out}");
}

#[test]
fn a_failed_test_build_writes_no_infrastructure_case_to_junit() {
    let harness = Harness::new("bf-junit");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let action = failed_action("//app:unit", "c1", "Rustc", "out/unit", &uri);
    let harness_13 = with_bep("bf-junit", 1, vec![action]);
    let (code, _, _) = harness_13.run(&["test", "--report=junit=out.xml"]);
    assert_eq!(code, 1i32);
    let text = fs::read_to_string(harness_13.workspace.join("out.xml")).expect("junit");
    let report = quick_junit::Report::deserialize_from_str(&text).expect("parse junit");
    assert!(report.test_suites.is_empty(), "{text}");
}

#[test]
fn coverage_reports_build_failures_too() {
    let harness = Harness::new("bf-coverage");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let action = failed_action("//app:unit", "c1", "Rustc", "out/unit", &uri);
    let harness_12 = with_bep("bf-coverage", 3, vec![action]);
    let (code, out, _) = harness_12.run(&["coverage", "--output=json"]);
    assert_eq!(code, 3i32, "{out}");
    assert_eq!(failures_of(&out).len(), 1, "{out}");
}

#[test]
fn several_actions_and_configurations_each_get_a_record() {
    let harness = Harness::new("bf-many");
    let one = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let two = stderr_file(&harness, "e2", &format!("{LINK_LINE}\n"));
    let lines = vec![
        failed_action("//a:lib", "c1", "Rustc", "out/a1", &one),
        failed_action("//a:lib", "c2", "Rustc", "out/a2", &two),
        failed_action("//b:bin", "c1", "CppLink", "out/b", &one),
    ];
    let harness_11 = with_bep("bf-many", 1, lines);
    let (_, out, _) = harness_11.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures.len(), 3, "{out}");
    assert_eq!(failures[0]["stage"], "compilation");
    assert_eq!(failures[1]["stage"], "linking");
    assert_eq!(failures[1]["configuration"], "c2");
    assert_eq!(failures[2]["stage"], "linking");
    assert_eq!(failures[2]["diagnostics"]["status"], "unknown");
    assert_eq!(failures[2]["tool"], "unknown");
}

#[test]
fn identical_failures_across_targets_and_configurations_are_counted_once() {
    let harness = Harness::new("bf-dedupe");
    let one = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let lines = vec![
        failed_action("//a:lib", "c1", "Rustc", "out/a1", &one),
        failed_action("//a:lib", "c2", "Rustc", "out/a2", &one),
        failed_action("//b:lib", "c1", "Rustc", "out/b1", &one),
        failed_action("//c:bin", "c1", "CppLink", "out/c", &one),
        failed_action("//d:bin", "c1", "CppLink", "out/d", &one),
    ];
    let harness_10 = with_bep("bf-dedupe", 1, lines);
    let (_, out, _) = harness_10.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures.len(), 3, "{out}");
    assert_eq!(failures[0]["target"], "//a:lib");
    assert_eq!(failures[0]["count"], 3i32);
    assert_eq!(failures[0]["targets"], json!(["//b:lib"]));
    assert!(failures[1].get("count").is_none());
    assert_eq!(failures[1]["target"], "//c:bin");
    assert_eq!(failures[2]["target"], "//d:bin");
}

#[test]
fn text_output_lists_every_merged_target_in_the_header() {
    let harness = Harness::new("bf-text-merge");
    let one = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let lines = vec![
        failed_action("//a:lib", "c1", "Rustc", "out/a1", &one),
        failed_action("//a:lib", "c2", "Rustc", "out/a2", &one),
        failed_action("//b:lib", "c1", "Rustc", "out/b1", &one),
    ];
    let harness_9 = with_bep("bf-text-merge", 1, lines);
    let (_, _, err) = harness_9.run(&["build", "--output=text"]);
    assert!(
        err.contains("build failure: //a:lib, //b:lib (compilation/compile_failed, Rustc) x3"),
        "{err}"
    );
}

#[test]
fn text_output_for_one_target_in_two_configurations_has_no_comma() {
    let harness = Harness::new("bf-text-cfg");
    let one = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let lines = vec![
        failed_action("//a:lib", "c1", "Rustc", "out/a1", &one),
        failed_action("//a:lib", "c2", "Rustc", "out/a2", &one),
    ];
    let harness_8 = with_bep("bf-text-cfg", 1, lines);
    let (_, _, err) = harness_8.run(&["build", "--output=text"]);
    assert!(
        err.contains("build failure: //a:lib (compilation/compile_failed, Rustc) x2"),
        "{err}"
    );
}

#[test]
fn non_ascii_paths_reach_the_record() {
    let harness = Harness::new("bf-unicode");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let line = failed_action(
        "//\u{fc}n\u{ef}:bin",
        "c1",
        "Rustc",
        "bazel-out/\u{fc}n\u{ef}/\u{65e5}\u{672c}",
        &uri,
    );
    let harness_7 = with_bep("bf-unicode", 1, vec![line]);
    let (_, out, _) = harness_7.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures[0]["target"], "//\u{fc}n\u{ef}:bin");
    assert_eq!(
        failures[0]["action"]["primary_output"],
        "bazel-out/\u{fc}n\u{ef}/\u{65e5}\u{672c}"
    );
}

#[test]
fn analysis_failure_has_no_action_and_leaves_unknown_facts_out() {
    let line = json!({
        "id": {"targetCompleted": {"label": "//a:t"}},
        "aborted": {"reason": "ANALYSIS_FAILURE", "description": "Analysis of target '//a:t' failed"},
    })
    .to_string();
    let harness = with_bep("bf-analysis", 1, vec![line]);
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 1i32);
    let failures = failures_of(&out);
    assert_eq!(failures.len(), 1, "{out}");
    assert_eq!(failures[0]["stage"], "analysis");
    assert_eq!(failures[0]["configuration"], "unknown");
    assert_eq!(failures[0]["action"]["mnemonic"], "unknown");
    assert_eq!(failures[0]["tool"], "unknown");
    assert_eq!(failures[0]["diagnostics"]["status"], "unknown");
}

#[test]
fn one_compile_error_is_not_buried_under_the_targets_it_stopped() {
    let files = Harness::new("bf-given-up");
    let uri = stderr_file(&files, "e1", &format!("{ERROR_LINE}\n"));
    let mut lines = vec![failed_action("//a:lib", "c1", "Rustc", "out/a", &uri)];
    lines.extend((0i32..20i32).map(|index| {
        json!({
            "id": {"targetCompleted": {"label": format!("//b:t{index}")}},
            "aborted": {"reason": "INCOMPLETE"},
        })
        .to_string()
    }));
    for command in ["build", "test", "lint"] {
        let harness = with_bep("bf-given-up", 1, lines.clone());
        harness.write_source("src/a.py", "x = 1\n");
        let (code, out, _) = harness.run(&[command, "--output=json"]);
        assert_eq!(code, 1i32, "{command}: {out}");
        let targets = failures_of(&out)
            .iter()
            .map(|failure| failure["target"].clone())
            .collect::<Vec<_>>();
        assert_eq!(targets, ["//a:lib"], "{command}: {out}");
        assert_eq!(
            event_codes(&json_events(&out)),
            ["bazel_failed"],
            "{command}"
        );
    }
}

#[test]
fn a_truncated_stream_keeps_the_status_and_says_it_is_incomplete() {
    let harness = Harness::new("bf-truncated");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let good = failed_action("//a:lib", "c1", "Rustc", "out/a", &uri);
    let harness_6 = Harness {
        bep_tail: cut_off_bep(r#"{"id":{"progress":{}},"progress":{}}"#),
        unterminated_bep: true,
        ..with_bep("bf-truncated", 7, vec![good])
    };
    let (code, out, _) = harness_6.run(&["build", "--output=json"]);
    assert_eq!(code, 7i32, "{out}");
    assert_eq!(failures_of(&out).len(), 1, "{out}");
    let events = json_events(&out);
    let notices = events_of_kind(&events, "notice");
    assert_eq!(notices[0]["code"], "build_events_incomplete");
}

#[test]
fn a_malformed_stream_never_changes_the_bazel_status() {
    let harness = Harness {
        bep_tail: dx_bep_testing::UNDECODABLE_FRAME.to_vec(),
        ..with_bep("bf-malformed", 9, Vec::new())
    };
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 9i32, "{out}");
    assert!(failures_of(&out).is_empty(), "{:?}", failures_of(&out));
    let events = json_events(&out);
    assert_eq!(event(&events, "command_finished")["exit_code"], 9i32);
}

#[test]
fn a_missing_event_file_is_said_not_guessed() {
    let mut harness = Harness::new("bf-missing");
    harness.bazel_code = 2i32;
    harness.skip_bep = true;
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 2i32, "{out}");
    assert!(failures_of(&out).is_empty(), "{:?}", failures_of(&out));
    let events = json_events(&out);
    assert_eq!(
        events_of_kind(&events, "notice")[0]["code"],
        "build_events_incomplete"
    );
}

#[test]
fn an_interrupted_build_is_a_cancellation_record() {
    let line = json!({
        "id": {"targetCompleted": {"label": "//a:t"}},
        "aborted": {"reason": "USER_INTERRUPTED"},
    })
    .to_string();
    let harness = with_bep("bf-cancel", 8, vec![line]);
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 8i32);
    assert_eq!(failures_of(&out)[0]["category"], "cancelled");
}

#[test]
fn a_signalled_bazel_reports_no_failures() {
    let mut harness = Harness::new("bf-signal");
    harness.signalled = true;
    let (_, out, _) = harness.run(&["build", "--output=json"]);
    assert!(failures_of(&out).is_empty(), "{out}");
}

#[test]
fn a_successful_build_reports_no_failures() {
    let harness = Harness::new("bf-ok");
    let (code, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(code, 0i32);
    assert!(failures_of(&out).is_empty(), "{:?}", failures_of(&out));
}

#[test]
fn json_stdout_holds_only_events() {
    let harness = Harness::new("bf-json-only");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let line = failed_action("//a:lib", "c1", "Rustc", "out/a", &uri);
    let harness_5 = with_bep("bf-json-only", 1, vec![line]);
    let (_, out, err) = harness_5.run(&["build", "--output=json"]);
    assert_eq!(json_events(&out).len(), out.lines().count());
    assert!(!err.contains("build failure"), "{err}");
}

#[test]
fn text_output_lists_the_failure_on_stderr() {
    let harness = Harness::new("bf-text");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let line = failed_action("//a:lib", "c1", "Rustc", "out/a", &uri);
    let harness_4 = with_bep("bf-text", 1, vec![line]);
    let (code, _, err) = harness_4.run(&["build", "--output=text"]);
    assert_eq!(code, 1i32);
    assert!(
        err.contains("build failure: //a:lib (compilation/compile_failed, Rustc)"),
        "{err}"
    );
    assert!(
        err.contains("error[E0425]: cannot find value `y` in this scope (app/src/main.rs:3:5)"),
        "{err}"
    );
    assert!(
        err.contains("\n    label: not found in this scope (app/src/main.rs:3:5)"),
        "{err}"
    );
    assert!(
        err.contains("\n    help: a local variable with a similar name exists: `x` (app/src/main.rs:3:5) suggests `x` [MaybeIncorrect]"),
        "{err}"
    );
}

#[test]
fn a_broken_stdout_keeps_the_bazel_status() {
    let harness = Harness::new("bf-broken");
    let uri = stderr_file(&harness, "e1", &format!("{ERROR_LINE}\n"));
    let line = failed_action("//a:lib", "c1", "Rustc", "out/a", &uri);
    let harness_3 = with_bep("bf-broken", 5, vec![line]);
    let inv = invocation(&["build", "--output=json"]);
    let runner = harness_3.runner();
    let code = harness_3.run_streams(
        &inv,
        &runner,
        &mut BrokenPipe { writes: 0 },
        &mut Vec::new(),
    );
    assert_eq!(code, 5i32);
}

#[test]
fn stderr_that_is_not_json_is_none_not_invented() {
    let harness = Harness::new("bf-plain");
    let uri = stderr_file(&harness, "e1", "  error: indented build script text\n");
    let line = failed_action("//a:lib", "c1", "Rustc", "out/a", &uri);
    let harness_2 = with_bep("bf-plain", 1, vec![line]);
    let (_, out, _) = harness_2.run(&["build", "--output=json"]);
    let failures = failures_of(&out);
    assert_eq!(failures[0]["diagnostics"]["status"], "none");
    assert_eq!(failures[0]["diagnostics"]["items"], json!([]));
}

#[test]
fn remote_stderr_is_unavailable() {
    let line = failed_action(
        "//a:lib",
        "c1",
        "Rustc",
        "out/a",
        "bytestream://cache/blobs/ab/1",
    );
    let harness = with_bep("bf-remote", 1, vec![line]);
    let (_, out, _) = harness.run(&["build", "--output=json"]);
    assert_eq!(failures_of(&out)[0]["diagnostics"]["status"], "unavailable");
}

#[test]
fn the_event_file_reaches_bazel_for_every_workflow_verb() {
    for verb in ["build", "test", "coverage"] {
        let harness = Harness::new("bf-flag");
        let inv = invocation(&[verb]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert!(
            run.argv[0]
                .iter()
                .any(|arg| arg.starts_with("--build_event_binary_file=")),
            "{verb}: {:?}",
            run.argv
        );
        assert!(
            run.argv[0]
                .iter()
                .any(|arg| arg == "--build_event_binary_file_path_conversion=false"),
            "{verb}: {:?}",
            run.argv
        );
    }
}

#[test]
fn coverage_leaves_testonly_support_targets_out_of_the_top_level() {
    let harness = Harness::new("bf-support");
    harness.query.script_test_support("//fixture:dirty_bin\n");
    let run = harness.probe_with(&invocation(&["coverage"]), &[Some(0i32)]);
    let argv = &run.argv[0];
    let scope = argv.iter().position(|arg| arg == "//...").expect("scope");
    assert_eq!(argv[scope + 1], "-//fixture:dirty_bin", "{argv:?}");
    let expressions = harness.query.test_support_expressions.borrow();
    assert!(
        expressions
            .iter()
            .any(|expression| expression.starts_with("let s = set(\"//...\") in ")),
        "{expressions:?}"
    );
}

#[test]
fn a_test_leaves_non_test_targets_to_bazel_without_a_query() {
    let harness = Harness::new("bf-tests-only");
    harness.query.script_test_support("//fixture:dirty_bin\n");
    let run = harness.probe_with(&invocation(&["test"]), &[Some(0i32)]);
    let argv = &run.argv[0];
    assert!(
        argv.iter().any(|arg| arg == "--build_tests_only"),
        "{argv:?}"
    );
    assert!(!argv.iter().any(|arg| arg.starts_with("-//")), "{argv:?}");
    assert!(harness.query.test_support_expressions.borrow().is_empty());
}

fn summary_of(harness: &Harness, lines: &[String]) -> ReportedFailures {
    summary_of_bytes(harness, &encode_bep(&lines.join("\n")).expect("bep"))
}

fn summary_of_bytes(harness: &Harness, bytes: &[u8]) -> ReportedFailures {
    let bep = harness.temp.join("summary.bep.bin");
    fs::write(&bep, bytes).expect("bep");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    report_build_failures(&bep, dx_output::OutputMode::Json, &mut out, &mut err).expect("reported")
}

fn compile_action(harness: &Harness, label: &str, mnemonic: &str, text: &str) -> String {
    let uri = stderr_file(harness, &label.replace(['/', ':'], "_"), text);
    failed_action(label, "c1", mnemonic, "out/bin", &uri)
}

#[test]
fn compile_only_failures_are_summarized_as_compile_only() {
    let harness = Harness::new("bf-sum-compile");
    let rustc = compile_action(&harness, "//a:lib", "Rustc", RENDERED_E0308);
    let clippy = compile_action(&harness, "//b:lib", "Clippy", RENDERED_E0308);
    let not_built = json!({
        "id": {"targetCompleted": {"label": "//c:top"}},
        "completed": {"success": false},
    })
    .to_string();
    let summary = summary_of(&harness, &[rustc, clippy, not_built.clone()]);
    assert_eq!(summary.count, 3);
    assert!(summary.compile_only);
    assert!(!summary_of(&harness, &[not_built]).compile_only);
}

#[test]
fn a_link_or_analysis_failure_is_not_compile_only() {
    let harness = Harness::new("bf-sum-mixed");
    let rustc = compile_action(&harness, "//a:lib", "Rustc", RENDERED_E0308);
    let link = compile_action(&harness, "//b:bin", "Rustc", &format!("{LINK_LINE}\n"));
    let summary = summary_of(&harness, &[rustc.clone(), link.clone()]);
    assert_eq!(summary.count, 2);
    assert!(!summary.compile_only);
    assert!(summary.build_stage);
    assert!(!summary_of(&harness, &[link]).compile_only);
    let analysis = json!({
        "id": {"targetCompleted": {"label": "//c:t"}},
        "aborted": {"reason": "ANALYSIS_FAILURE", "description": "Analysis of target '//c:t' failed"},
    })
    .to_string();
    let summary_2 = summary_of(&harness, &[rustc, analysis]);
    assert_eq!(summary_2.count, 2);
    assert!(!summary_2.compile_only);
    assert!(!summary_2.build_stage);
}

#[test]
fn an_empty_or_cut_off_stream_is_not_compile_only() {
    let harness = Harness::new("bf-sum-cut");
    assert_eq!(summary_of(&harness, &[]), ReportedFailures::default());
    let rustc = compile_action(&harness, "//a:lib", "Rustc", RENDERED_E0308);
    let mut stream = encode_bep(&rustc).expect("bep");
    stream.extend(cut_off_bep(r#"{"id":{"progress":{}},"progress":{}}"#));
    let cut = summary_of_bytes(&harness, &stream);
    assert_eq!(cut.count, 1);
    assert!(!cut.compile_only);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let missing = report_build_failures(
        &harness.temp.join("absent.json"),
        dx_output::OutputMode::Json,
        &mut out,
        &mut err,
    );
    assert_eq!(missing, Ok(ReportedFailures::default()));
}

#[test]
fn a_failure_set_read_once_reports_like_reading_the_stream_each_time() {
    let harness = Harness::new("bf-collected");
    let rustc = compile_action(&harness, "//a:lib", "Rustc", RENDERED_E0308);
    let skipped = json!({
        "id": {"targetCompleted": {"label": "//c:top"}},
        "completed": {"success": false},
    })
    .to_string();
    let bep = harness.temp.join("collected.bep.bin");
    fs::write(&bep, encode_bep(&[rustc, skipped].join("\n")).expect("bep")).expect("bep");
    let foreign = Foreign::default();
    let output = dx_output::OutputMode::Json;
    let (mut read_out, mut read_err) = (Vec::new(), Vec::new());
    let read = report_unseen(
        &bep,
        &foreign,
        output,
        (&mut read_out, &mut read_err),
        &mut BTreeSet::new(),
    );
    let collected = read_build_failures(&bep).expect("readable stream");
    let mut printed = BTreeSet::new();
    for round in 0..2 {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let reused = report_collected(
            &collected,
            &foreign,
            output,
            (&mut out, &mut err),
            &mut printed,
        );
        assert_eq!(reused, read, "round {round}");
        if round == 0 {
            assert_eq!(out, read_out);
            assert_eq!(err, read_err);
        } else {
            assert!(out.is_empty(), "already printed failures are not repeated");
        }
    }
    assert!(read_build_failures(&harness.temp.join("absent.bep")).is_none());
}

#[test]
fn a_check_that_follows_its_failed_target_adds_no_failure_of_its_own() {
    let harness = Harness::new("bf-checked");
    let not_built = |label: &str| {
        json!({
            "id": {"targetCompleted": {"label": label}},
            "completed": {"success": false},
        })
        .to_string()
    };
    let lines = [
        compile_action(&harness, "//a:lib", "Rustc", RENDERED_E0308),
        compile_action(
            &harness,
            "//a:wrapped_upstream",
            "CppCompile",
            "a.c:1:1: error: unknown type name 'x'\n",
        ),
        not_built("//a:lib.lint"),
        not_built("//a:wrapped.lint"),
        not_built("//a:fine.lint"),
    ];
    let bep = harness.temp.join("checked.bep.bin");
    fs::write(&bep, encode_bep(&lines.join("\n")).expect("bep")).expect("bep");
    let foreign = Foreign {
        owners: ["lib", "wrapped", "fine"]
            .map(|name| (format!("//a:{name}.lint"), format!("//a:{name}")))
            .into(),
        ..Foreign::default()
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let _reported = report_unseen(
        &bep,
        &foreign,
        dx_output::OutputMode::Json,
        (&mut out, &mut err),
        &mut BTreeSet::new(),
    )
    .expect("reported");
    let mut found: Vec<(String, String)> = failures_of(&String::from_utf8(out).expect("utf-8"))
        .iter()
        .map(|failure| {
            let text = |key: &str| failure[key].as_str().unwrap_or_default().to_owned();
            (text("target"), text("category"))
        })
        .collect();
    found.sort();
    let expected = [
        ("//a:fine", "target_not_built"),
        ("//a:lib", "compile_failed"),
        ("//a:wrapped_upstream", "compile_failed"),
    ]
    .map(|(target, category)| (target.to_owned(), category.to_owned()));
    assert_eq!(found, expected);
}
