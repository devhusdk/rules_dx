use super::test_support::{
    Harness, RENDERED_E0308, event_codes, events_of_kind, failed_action, finished_event,
    json_events, next_steps, stderr_diagnostics, stderr_file,
};
use dx_plan::resolve::QueryResult;
use quality_result::proto::Convergence;
use quality_result::{decode_validated, encode_validated};
use std::fs;

fn located(source: &str, start: u64, end: u64) -> Harness {
    let mut harness = Harness::new("text-location");
    harness.write_source("src/a.py", source);
    let mut diagnostic = Harness::diagnostic("unused", false);
    diagnostic.start_byte = Some(start);
    diagnostic.end_byte = Some(end);
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![diagnostic], vec![]),
    ));
    harness
}

fn clean() -> Harness {
    let mut harness = Harness::new("text-clean");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness
}

fn first_error(out: &str) -> serde_json::Value {
    let events = json_events(out);
    events_of_kind(&events, "error")[0].clone()
}

fn finished_code(out: &str) -> i64 {
    finished_event(&json_events(out))["exit_code"]
        .as_i64()
        .expect("exit_code")
}

#[test]
fn unicode_locations_count_scalar_values_in_text_and_json() {
    let source = "\u{fc}=\u{1f496}x\n";
    let (code, out, err) = located(source, 7, 8).run(&["lint", "//...", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    let text = format!("{out}{err}");
    assert!(text.contains("src/a.py:1:4: warning: unused"), "{text}");
    let (code_3, out_2, _) = located(source, 7, 8).run(&["lint", "//...", "--output=json"]);
    assert_eq!(code_3, 1i32);
    let events = json_events(&out_2);
    let range = &events_of_kind(&events, "diagnostic")[0]["range"];
    assert_eq!(range["start_line"], serde_json::json!(1i32));
    assert_eq!(range["start_column"], serde_json::json!(4i32));
}

#[test]
fn crlf_sources_locate_the_second_line() {
    let source = "a = 1\r\nb = 2\r\n";
    let (code, out, err) = located(source, 7, 8).run(&["lint", "//...", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("src/a.py:2:1: warning: unused [lint-tool/rule]"),
        "{text}"
    );
    let (_, json, _) = located(source, 7, 8).run(&["lint", "//...", "--output=json"]);
    let events = json_events(&json);
    let range = &events_of_kind(&events, "diagnostic")[0]["range"];
    assert_eq!(range["start_line"], serde_json::json!(2i32));
    assert_eq!(range["start_column"], serde_json::json!(1i32));
}

#[test]
fn unlocated_diagnostics_say_so_and_never_invent_a_position() {
    let mut harness = Harness::new("text-unlocated");
    harness.write_source("src/a.py", "x = 1\n");
    let mut diagnostic = Harness::diagnostic("config is stale", false);
    diagnostic.path = String::new();
    diagnostic.start_byte = None;
    diagnostic.end_byte = None;
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![diagnostic], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "//...", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    let text = format!("{out}{err}");
    assert!(
        text.contains("(no file): warning: config is stale [lint-tool/rule]"),
        "{text}"
    );
    assert!(!text.contains(":1:1"), "{text}");
}

#[test]
fn managed_changes_print_the_exact_quoted_apply_command() {
    let mut harness = Harness::new("text-apply-hint");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    let (code, _, err) = harness.run(&["lint", "//...", "--output=text", "--", "--config=ci"]);
    assert_eq!(code, 1i32);
    assert!(
        err.contains(
            "1 file(s) need changes. Apply them with: dx lint --apply //... -- --config=ci\n"
        ),
        "{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    let (_, json_out, json_err) = harness.run(&["lint", "//...", "--output=json"]);
    assert!(!json_err.contains("Apply them"), "{json_err}");
    assert!(
        event_codes(&json_events(&json_out)).contains(&"changes_proposed"),
        "{json_out}"
    );
}

#[test]
fn tool_failure_text_and_json_agree_on_cause_and_status() {
    let build = || {
        let mut harness = Harness {
            bazel_code: 1,
            ..Harness::new("text-tool-failure")
        };
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        harness
    };
    let (text_code, _, err) = build().run(&["lint", "//...", "--output=text"]);
    let (json_code, out, _) = build().run(&["lint", "//...", "--output=json"]);
    assert_eq!(text_code, json_code);
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "analysis_failed",
            "lint analysis failed with Bazel exit 1; results are incomplete"
        )],
        "{err}"
    );
    assert_eq!(
        next_steps(&err),
        ["fix the Bazel error above, then run: dx lint //..."],
        "{err}"
    );
    assert!(!err.contains("--apply"), "{err}");
    let events = json_events(&out);
    let codes: Vec<&str> = events_of_kind(&events, "error")
        .iter()
        .filter_map(|event| event["code"].as_str())
        .collect();
    assert!(codes.contains(&"analysis_failed"), "{codes:?}");
    assert_eq!(finished_code(&out), i64::from(json_code));
}

#[test]
fn a_failed_clippy_build_lists_the_rustc_error_in_text_and_json() {
    let build = || {
        let harness = Harness::new("text-clippy-compile");
        harness.write_source("app/src/main.rs", "fn main() {}\n");
        let uri = stderr_file(&harness, "clippy", RENDERED_E0308);
        let action = failed_action(
            "//app:bin",
            "c1",
            "Clippy",
            "out/bin.clippy.diagnostics",
            &uri,
        );
        Harness {
            bazel_code: 1,
            raw_bep: Some(vec![action]),
            ..harness
        }
    };
    let (text_code, _, err) = build().run(&["lint", "//...", "--output=text"]);
    let (json_code, out, _) = build().run(&["lint", "//...", "--output=json"]);
    assert_eq!(text_code, 1i32, "{err}");
    assert_eq!(json_code, 1i32, "{out}");
    assert!(
        err.contains("dx: build failure: //app:bin (compilation/compile_failed, Clippy)"),
        "{err}"
    );
    assert!(
        err.contains("error[E0308]: mismatched types (app/src/main.rs:4:26)"),
        "{err}"
    );
    let events = json_events(&out);
    let failures = events_of_kind(&events, "build_failure");
    assert_eq!(failures.len(), 1, "{out}");
    let failure = &failures[0];
    assert_eq!(failure["category"], "compile_failed");
    assert_eq!(failure["tool"], "clippy");
    let item = &failure["diagnostics"]["items"][0];
    assert_eq!(item["message"], "mismatched types");
    assert_eq!(item["path"], "app/src/main.rs");
    assert_eq!(item["line"], 4i32);
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "bazel_failed",
            "lint build failed with Bazel exit 1; results are incomplete"
        )],
        "{err}"
    );
    assert_eq!(
        next_steps(&err),
        ["fix the compile errors above, then run: dx lint //..."],
        "{err}"
    );
    let errors = events_of_kind(&events, "error");
    assert!(
        errors
            .iter()
            .any(|event| event["code"] == "bazel_failed" && event["cause"] == "bazel"),
        "{out}"
    );
    assert!(!event_codes(&events).contains(&"analysis_failed"), "{out}");
    assert_eq!(finished_code(&out), 1);
}

#[test]
fn disk_full_text_and_json_agree_on_host_cause_and_exit_36() {
    let build = || {
        let mut harness = Harness {
            bazel_code: 36,
            free_disk_bytes: Some(1 << 20i32),
            ..Harness::new("text-disk-full")
        };
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        harness
    };
    let (text_code, _, err) = build().run(&["lint", "//...", "--output=text"]);
    let (json_code, out, _) = build().run(&["lint", "//...", "--output=json"]);
    assert_eq!(text_code, 36i32);
    assert_eq!(json_code, 36i32);
    assert!(
        matches!(
            stderr_diagnostics(&err).as_slice(),
            [("disk_low", _), ("disk_full", message)]
                if message.starts_with("Bazel exited 36 with 1.0 MiB free at ")
        ),
        "{err}"
    );
    assert_eq!(
        next_steps(&err),
        ["free disk space (try `dx worktree prune --apply`) and run the command again."],
        "{err}"
    );
    let events = json_events(&out);
    let errors: Vec<_> = events_of_kind(&events, "error")
        .into_iter()
        .map(|error| (&error["code"], &error["cause"], &error["status"]))
        .collect();
    assert_eq!(
        errors,
        [(
            &serde_json::json!("disk_full"),
            &serde_json::json!("host"),
            &serde_json::json!(36i32)
        )],
        "{out}"
    );
    assert_eq!(finished_code(&out), 36);
}

#[test]
fn disk_full_from_a_query_text_and_json_agree_on_host_cause_and_exit_36() {
    let build = || {
        let harness = Harness {
            free_disk_bytes: Some(1 << 20i32),
            ..Harness::new("text-query-disk-full")
        };
        harness.write_source("src/a.py", "x = 1\n");
        harness.write_source("src/BUILD.bazel", "");
        harness.query.outputs.borrow_mut().push(QueryResult {
            code: Some(36i32),
            stderr: b"ERROR: no space left\n".to_vec(),
            stdout: Vec::new(),
        });
        harness
    };
    let (text_code, _, err) = build().run(&["lint", "src/a.py", "--output=text"]);
    let (json_code, out, _) = build().run(&["lint", "src/a.py", "--output=json"]);
    assert_eq!(text_code, 36i32, "{err}");
    assert_eq!(json_code, 36i32);
    assert!(err.contains("dx: disk_full: query "), "{err}");
    assert!(err.contains("dx worktree prune --apply"), "{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(errors[0]["code"], serde_json::json!("disk_full"));
    assert_eq!(errors[0]["cause"], serde_json::json!("host"));
    assert_eq!(errors[0]["status"], serde_json::json!(36i32));
    assert_eq!(finished_code(&out), 36);
}

#[test]
fn nonconvergence_text_and_json_agree_and_suggest_a_check_rerun() {
    let build = || {
        let mut harness = Harness::new("text-nonconvergence");
        harness.write_source("src/a.py", "x = 1\n");
        let bytes = harness.valid_result(vec![], vec![]);
        let mut result = decode_validated(&bytes).expect("valid");
        result.convergence = i32::from(Convergence::Oscillation);
        result.completed_rounds = 3;
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            encode_validated(&result).expect("encode"),
        ));
        harness
    };
    let (text_code, _, err) = build().run(&["lint", "//...", "--output=text"]);
    let (json_code, out, _) = build().run(&["lint", "//...", "--output=json"]);
    assert_eq!(text_code, json_code);
    assert_eq!(
        stderr_diagnostics(&err),
        [(
            "not_converged",
            "//test:corpus did not converge: OSCILLATION after 3 round(s) of lint-tool"
        )],
        "{err}"
    );
    assert_eq!(
        next_steps(&err),
        ["fix the conflicting tool configuration, then run: dx lint //..."],
        "{err}"
    );
    assert_eq!(
        first_error(&out)["code"],
        serde_json::json!("not_converged")
    );
    assert_eq!(finished_code(&out), i64::from(json_code));
}

#[test]
fn incomplete_collection_text_and_json_agree_on_the_cause() {
    let build = || {
        let mut harness = clean();
        harness.skip_bep = true;
        harness
    };
    let (text_code, _, err) = build().run(&["lint", "//...", "--output=text"]);
    let (json_code, out, _) = build().run(&["lint", "//...", "--output=json"]);
    assert_eq!(text_code, json_code);
    assert_ne!(text_code, 0i32);
    let error = first_error(&out);
    let code = error["code"].as_str().expect("code");
    let message = error["message"].as_str().expect("message");
    assert_eq!(stderr_diagnostics(&err), [(code, message)], "{err}");
    assert_eq!(error["cause"], serde_json::json!("collection"));
    assert_eq!(
        next_steps(&err),
        ["results are incomplete; run the command again."],
        "{err}"
    );
}

#[test]
fn report_write_failure_text_and_json_agree_and_name_the_next_step() {
    let args = |output: &'static str| ["lint", output, "--report=sarif=nodir/out.sarif"];
    let (text_code, _, err) = clean().run(&args("--output=text"));
    let (json_code, out, _) = clean().run(&args("--output=json"));
    assert_eq!(text_code, json_code);
    assert_eq!(text_code, 1i32);
    assert!(
        matches!(
            stderr_diagnostics(&err).as_slice(),
            [("report_failed", message)]
                if message.starts_with("failed to write sarif report to ")
        ),
        "{err}"
    );
    assert_eq!(
        next_steps(&err),
        ["make the report destination writable and run the command again."],
        "{err}"
    );
    let error = first_error(&out);
    assert_eq!(error["code"], serde_json::json!("report_failed"));
    assert_eq!(error["cause"], serde_json::json!("report"));
}

#[test]
fn presentation_flags_change_neither_findings_nor_exit() {
    let render = |extra: &[&str]| {
        let mut words = vec!["lint", "//...", "--output=text"];
        words.extend_from_slice(extra);
        let (code, out, err) = located("x = 1\n", 0, 1).run(&words);
        let warnings: Vec<(String, String)> = format!("{out}{err}")
            .lines()
            .filter_map(|line| line.split_once(": warning: "))
            .map(|(location, message)| (location.to_owned(), message.to_owned()))
            .collect();
        (code, warnings)
    };
    let plain = render(&[]);
    assert_eq!(
        plain,
        (
            1i32,
            vec![(
                "src/a.py:1:1".to_owned(),
                "unused [lint-tool/rule]".to_owned()
            )]
        )
    );
    for extra in [&["--quiet"][..], &["--verbose"][..], &["--color=never"][..]] {
        assert_eq!(render(extra), plain, "{extra:?}");
    }
}

#[test]
fn suggested_commands_never_name_unsupported_or_destructive_actions() {
    let mut harness = Harness {
        bazel_code: 1,
        ..Harness::new("text-banned")
    };
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    let (_, out, err) = harness.run(&["lint", "//...", "--output=text"]);
    let text = format!("{out}{err}");
    for banned in [
        "dry-run",
        "dx bazel",
        "dx verify",
        "dx rerun",
        "dx hooks",
        "dx setup",
        "--bazel",
        "--cwd",
        "--log-level",
        "rm -",
        "reset --hard",
        "clean --expunge",
    ] {
        assert!(!text.contains(banned), "{banned}: {text}");
    }
}

#[test]
fn check_prints_one_text_line_per_diagnostic_and_keeps_json_events() {
    let two = || {
        let mut harness = Harness::new("text-check-lines");
        harness.write_source("src/a.py", "a = 1\nb = 2\n");
        let mut first = Harness::diagnostic("unused a", false);
        first.start_byte = Some(0);
        first.end_byte = Some(1);
        let mut second = Harness::diagnostic("unused b", false);
        second.start_byte = Some(6);
        second.end_byte = Some(7);
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![first, second], vec![]),
        ));
        harness
    };
    let (code, out, err) = two().run(&["check", "//...", "--output=text"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let text = format!("{out}{err}");
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("src/a.py:"))
        .collect();
    assert!(!lines.is_empty(), "{text}");
    for line in &lines {
        assert!(
            *line == "src/a.py:1:1: warning: unused a [lint-tool/rule]"
                || *line == "src/a.py:2:1: warning: unused b [lint-tool/rule]",
            "{line}"
        );
    }
    let first = lines
        .iter()
        .filter(|line| line.contains("unused a"))
        .count();
    let second = lines
        .iter()
        .filter(|line| line.contains("unused b"))
        .count();
    assert_eq!(first, second, "{text}");
    assert!(!text.contains("\"event\""), "{text}");

    let (code_2, json, _) = two().run(&["check", "//...", "--output=json"]);
    assert_eq!(code_2, 1i32, "{json}");
    assert!(json.lines().all(|line| line.starts_with('{')), "{json}");
    let events = json_events(&json);
    let diagnostics = events_of_kind(&events, "diagnostic");
    assert_eq!(diagnostics.len(), first + second, "{json}");
    for diagnostic in &diagnostics {
        assert_eq!(diagnostic["path"], serde_json::json!("src/a.py"));
        assert_eq!(diagnostic["rule"], serde_json::json!("lint-tool/rule"));
    }
    assert!(!json.contains("src/a.py:1:1:"), "{json}");
}
