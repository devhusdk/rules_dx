use super::fixtures::{
    Request, Tool, batched_request, delegated_request, edited, parsed, plan_fixture, stable,
    tool_request,
};
use super::tool_plans::upstream_only_result;
use quality_result::proto::{Diagnostic, QualityResult};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const CLIPPY: Tool = Tool {
    class: "rust",
    file: "src/main.rs",
    id: "clippy",
};
const RUSTC: Tool = Tool {
    class: "rust",
    file: "src/main.rs",
    id: "rustc",
};
const LEN_ZERO: &str = "let y = v.len() == 0;\n";
const MISMATCH: &str = "fn f(x: i32) {}\nfn g() { f(\"oops\"); }\n";

fn span(file: &str, bytes: [u32; 2], start: [u32; 2], end: [u32; 2]) -> Value {
    json!({
        "file_name": file,
        "byte_start": bytes[0],
        "byte_end": bytes[1],
        "line_start": start[0],
        "column_start": start[1],
        "line_end": end[0],
        "column_end": end[1],
        "is_primary": true,
        "text": [],
        "label": null,
        "suggested_replacement": null,
        "suggestion_applicability": null,
        "expansion": null,
    })
}

fn suggesting(mut at: Value, text: &str, applicability: &str) -> Value {
    at["suggested_replacement"] = json!(text);
    at["suggestion_applicability"] = json!(applicability);
    at
}

fn message(
    level: &str,
    code: Option<&str>,
    text: &str,
    spans: &[Value],
    children: &[Value],
) -> Value {
    json!({
        "$message_type": "diagnostic",
        "message": text,
        "code": code.map(|name| json!({"code": name, "explanation": null})),
        "level": level,
        "spans": spans,
        "children": children,
        "rendered": null,
    })
}

fn lines(messages: &[Value]) -> String {
    let lines: Vec<String> = messages.iter().map(Value::to_string).collect();
    lines.join("\n")
}

fn len_zero(applicability: &str) -> String {
    len_zero_in(CLIPPY.file, applicability)
}

fn len_zero_in(file: &str, applicability: &str) -> String {
    let at = || span(file, [8, 20], [1, 9], [1, 21]);
    let help = message(
        "help",
        None,
        "use is_empty",
        &[suggesting(at(), "!v.is_empty()", applicability)],
        &[],
    );
    lines(&[
        json!({"$message_type": "artifact", "artifact": "bazel-out/bin/src/lib-123.d", "emit": "dep-info"}),
        message(
            "warning",
            Some("clippy::len_zero"),
            "length comparison to zero",
            &[at()],
            &[help],
        ),
        message("warning", None, "1 warning emitted", &[], &[]),
    ])
}

fn delegated(tool: &Tool, text: &str, log: &str) -> Request {
    let capability = if tool.id == "rustc" {
        "typecheck"
    } else {
        "lint"
    };
    delegated_request(
        tool_request(tool, capability, text),
        tool.id,
        &[("up.log", log)],
        &[],
    )
}

fn reported(made: Request) -> QualityResult {
    let (fixture, planned) = plan_fixture(made);
    let stage = &planned.stages[0];
    assert_eq!(stage.checks, []);
    assert!(stage.fix.is_none());
    parsed(&fixture, &stable(Vec::new())).unwrap()
}

#[test]
fn clippy_reports_the_upstream_finding() {
    let result = reported(delegated(&CLIPPY, LEN_ZERO, &len_zero("MachineApplicable")));
    assert_eq!(result.initial_diagnostics.len(), 1);
    let finding = &result.initial_diagnostics[0];
    assert_eq!(finding.rule_id, "clippy::len_zero");
    assert_eq!(finding.path, "src/main.rs");
    assert_eq!((finding.start_byte, finding.end_byte), (Some(8), Some(20)));
    assert!(!finding.fixable);
}

#[test]
fn clippy_places_and_fixes_a_finding_in_a_linked_source() {
    let log = len_zero_in(
        "bazel-out/k8-fastbuild/bin/src/main.rs",
        "MachineApplicable",
    );
    let result = reported(delegated(&CLIPPY, LEN_ZERO, &log));
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].path, "src/main.rs");
    let related = &result.initial_diagnostics[0].related;
    assert_eq!(related.len(), 1);
    assert_eq!(related[0].path, "src/main.rs");

    let made = delegated(&CLIPPY, LEN_ZERO, &log);
    let fixed = upstream_only_result(&made.1, &made.2);
    assert!(fixed.initial_diagnostics[0].fixable);
    assert_eq!(fixed.terminal_diagnostics, Vec::<Diagnostic>::new());
}

#[test]
fn a_finding_in_no_checked_file_names_the_file_without_the_configuration() {
    let log = |file: &str, code: &str| {
        message(
            "warning",
            Some(code),
            "odd",
            &[span(file, [0, 1], [2, 5], [2, 6])],
            &[],
        )
    };
    let linked = json!({
        "$message_type": "dx_linked_sources",
        "generated": ["src/generated.rs"],
        "paths": ["src/part.rs"],
    });
    let text = |generated: &str| {
        lines(&[
            log(generated, "clippy::len_zero"),
            log(generated, "unused_variables"),
            log(generated, "unused_crate_dependencies"),
            log("bazel-out/k8-opt/bin/src/part.rs", "unused_variables"),
            log("src/direct.rs", "unused_variables"),
            linked.clone(),
            log("external/dep/lib.rs", "unused_variables"),
            log("/rustc/abc/library/core/src/x.rs", "unused_variables"),
            message("warning", None, "2 warnings emitted", &[], &[]),
        ])
    };
    let made = "generated file src/generated.rs:2:5: odd";
    let shared = [
        ("", "unused_variables", made),
        ("", "unused_variables", "src/direct.rs:2:5: odd"),
        ("", "unused_variables", "src/part.rs:2:5: odd"),
    ];
    let instrumented = "src/generated.rs";
    let plain = "bazel-out/k8-fastbuild/bin/src/generated.rs";
    for (tool, generated, own) in [
        (&CLIPPY, plain, vec![("", "clippy::len_zero", made)]),
        (&CLIPPY, instrumented, vec![("", "clippy::len_zero", made)]),
        (&RUSTC, plain, Vec::new()),
        (&RUSTC, instrumented, Vec::new()),
    ] {
        let result = reported(delegated(tool, LEN_ZERO, &text(generated)));
        let shown: Vec<(&str, &str, &str)> = result
            .initial_diagnostics
            .iter()
            .map(|found| {
                (
                    found.path.as_str(),
                    found.rule_id.as_str(),
                    found.message.as_str(),
                )
            })
            .collect();
        let want: Vec<(&str, &str, &str)> = own.into_iter().chain(shared).collect();
        assert_eq!(shown, want, "{} {generated}", tool.id);
    }
}

#[test]
fn clippy_places_related_spans_on_the_declared_files() {
    let mut primary = span("src/a.rs", [0, 1], [1, 1], [1, 2]);
    primary["label"] = json!("expected `i32`");
    let mut other = span("src/b.rs", [0, 1], [2, 2], [2, 3]);
    other["is_primary"] = json!(false);
    other["label"] = json!("defined here");
    let note = message(
        "note",
        None,
        "see std",
        &[span("/rustc/x/core.rs", [0, 1], [1, 1], [1, 2])],
        &[],
    );
    let log = message(
        "warning",
        Some("E0308"),
        "mismatched types",
        &[primary, other],
        &[note],
    )
    .to_string();
    let result = reported(delegated_request(
        batched_request(
            &CLIPPY,
            "lint",
            &[("src/a.rs", "let x;\n"), ("src/b.rs", "a\r\n\u{e9}y\n")],
        ),
        CLIPPY.id,
        &[("up.log", &log)],
        &[],
    ));
    assert_eq!(result.initial_diagnostics.len(), 1);
    let finding = &result.initial_diagnostics[0];
    let related: Vec<(&str, Option<u64>, Option<u64>)> = finding
        .related
        .iter()
        .map(|item| (item.path.as_str(), item.start_byte, item.end_byte))
        .collect();
    assert_eq!(related.len(), 3);
    assert_eq!(related[0].0, "src/a.rs");
    assert_eq!(related[1], ("src/b.rs", Some(5), Some(6)));
    assert_eq!(related[2].0, "");
    assert_eq!(finding.related[2].message, "see std");
    assert!(!finding.fixable);
}

#[test]
fn clippy_applies_an_unsafe_suggestion_only_with_unsafe_fixes() {
    for (applicability, unsafe_fixes, applied) in [
        ("MachineApplicable", false, true),
        ("MaybeIncorrect", false, false),
        ("MaybeIncorrect", true, true),
    ] {
        let made = delegated(&CLIPPY, LEN_ZERO, &len_zero(applicability));
        edited(&made.2, |doc| doc["unsafe_fixes"] = json!(unsafe_fixes));
        let result = upstream_only_result(&made.1, &made.2);
        assert_eq!(result.initial_diagnostics.len(), 1);
        let finding = &result.initial_diagnostics[0];
        assert_eq!(finding.fixable, applied);
        assert_eq!(
            finding.unfixable_reason,
            if applied { "" } else { "no_change" }
        );
        assert_eq!(
            result.terminal_diagnostics.len(),
            usize::from(!applied),
            "{applicability}"
        );
        let edits: Vec<&[u8]> = result
            .replacements
            .iter()
            .flat_map(|file| &file.edits)
            .map(|edit| edit.replacement.as_slice())
            .collect();
        let want: &[&[u8]] = if applied { &[b"!v.is_empty()"] } else { &[] };
        assert_eq!(edits, want);
    }
}

#[test]
fn clippy_places_the_remaining_findings_on_the_fixed_text() {
    let binding = || span(CLIPPY.file, [0, 23], [1, 1], [3, 2]);
    let help = message(
        "help",
        None,
        "consider using the match body instead",
        &[suggesting(binding(), "{}", "MachineApplicable")],
        &[],
    );
    let log = lines(&[
        message(
            "warning",
            Some("clippy::match_single_binding"),
            "this match could be replaced by its body itself",
            &[binding()],
            &[help],
        ),
        message(
            "warning",
            Some("clippy::len_zero"),
            "length comparison to zero",
            &[span(CLIPPY.file, [32, 44], [4, 9], [4, 21])],
            &[],
        ),
        message(
            "warning",
            Some("clippy::wildcard_in_or_patterns"),
            "wildcard match arm",
            &[span(CLIPPY.file, [14, 21], [2, 5], [2, 12])],
            &[],
        ),
    ]);
    let made = delegated(
        &CLIPPY,
        "match x {\n    _ => {}\n}\nlet y = v.len() == 0;\n",
        &log,
    );
    let result = upstream_only_result(&made.1, &made.2);
    let placed: BTreeSet<_> = result
        .terminal_diagnostics
        .iter()
        .map(|item| (item.rule_id.as_str(), item.start_byte, item.end_byte))
        .collect();
    assert_eq!(
        placed,
        BTreeSet::from([
            ("clippy::len_zero", Some(11), Some(23)),
            ("clippy::wildcard_in_or_patterns", Some(0), Some(2)),
        ]),
        "a finding after the fix moves with its text; one inside it covers the replacement"
    );
}

#[test]
fn rustc_reports_the_upstream_finding_and_plans_no_fix() {
    let log = message(
        "error",
        Some("E0308"),
        "mismatched types",
        &[span(RUSTC.file, [24, 29], [2, 13], [2, 17])],
        &[],
    )
    .to_string();
    let result = reported(delegated(&RUSTC, MISMATCH, &log));
    assert_eq!(result.initial_diagnostics.len(), 1);
    let finding = &result.initial_diagnostics[0];
    assert_eq!(finding.rule_id, "E0308");
    assert_eq!(finding.path, "src/main.rs");
    assert_eq!((finding.start_byte, finding.end_byte), (Some(28), Some(32)));
    assert!(!finding.fixable);
}

#[test]
fn an_empty_rustc_report_has_no_findings() {
    let result = reported(delegated(&RUSTC, MISMATCH, ""));
    assert_eq!(result.initial_diagnostics, Vec::<Diagnostic>::new());
}

#[test]
fn a_missing_upstream_report_fails_the_action() {
    for (tool, text) in [(&CLIPPY, LEN_ZERO), (&RUSTC, MISMATCH)] {
        let made = delegated(tool, text, "");
        let (fixture, _planned) = plan_fixture(made);
        std::fs::remove_file(fixture.root.join("up.log")).unwrap();
        let error = parsed(&fixture, &stable(Vec::new())).unwrap_err();
        assert!(error.contains("upstream diagnostics"), "{error}");
        assert!(error.contains(tool.id), "{error}");
    }
}

#[test]
fn clang_tidy_without_an_upstream_report_fails_the_action() {
    let tool = Tool {
        class: "cpp",
        file: "a.c",
        id: "clang_tidy",
    };
    let (fixture, planned) = plan_fixture(tool_request(
        &tool,
        "lint",
        "int check(int value) {\n  return value;\n}\n",
    ));
    assert_eq!(planned.stages[0].checks, []);
    assert_eq!(
        parsed(&fixture, &stable(Vec::new())).unwrap_err(),
        "pipeline failed: tool execution failed for clang_tidy: clang_tidy requires upstream diagnostics from a declared delegated action: direct execution without the authoritative compilation context is rejected (shard core)"
    );
}
