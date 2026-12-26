use super::{
    ActionCounts, FailureFacts, FindingCounts, FinishedCounts, GenerationDetail, MnemonicCpu,
    PhaseWall, command_finished, command_started, error_event, failure_event,
    generation_error_event, operation_event, quality_started, report_event, schema,
    selection_event,
};
use crate::diagnostics::Excerpt;
use dx_error::Location;
use dx_error::code::ErrorCode;
use serde_json::Value;
use std::collections::BTreeMap;

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn failure_events_carry_cause_status_and_excerpt() {
    let excerpt = Excerpt {
        text: "ERROR: boom".to_owned(),
        truncated: true,
    };
    let event = failure_event(
        ErrorCode::QueryFailed,
        "query failed",
        None,
        &FailureFacts {
            cause: "query",
            excerpt: Some(&excerpt),
            location: Some(&Location::new("app/BUILD.bazel").with_line(Some(3))),
            next: Some("free disk space."),
            status: Some(7i32),
        },
    )
    .expect("event");
    assert_eq!(event["event"], "error");
    assert_eq!(event["cause"], "query");
    assert_eq!(event["exit_code"], 7u64);
    assert_eq!(event["excerpt"], "ERROR: boom");
    assert_eq!(event["truncated"], true);
    assert_eq!(event["next"], "free disk space.");
    assert_eq!(event["path"], "app/BUILD.bazel");
    assert_eq!(event["line"], 3u64);
    let bare = failure_event(
        ErrorCode::InvalidScope,
        "bad scope",
        Some("resolve"),
        &FailureFacts {
            cause: "input",
            excerpt: None,
            location: None,
            next: None,
            status: None,
        },
    )
    .expect("event");
    assert_eq!(bare["phase"], "resolve");
    assert_eq!(bare.get("exit_code"), None);
    assert_eq!(bare.get("excerpt"), None);
    assert_eq!(bare.get("truncated"), None);
    assert_eq!(bare.get("next"), None);
    assert_eq!(bare.get("path"), None);
    assert_eq!(bare.get("line"), None);
    let whole_file = failure_event(
        ErrorCode::InvalidConfig,
        "unknown tool",
        None,
        &FailureFacts {
            cause: "input",
            excerpt: None,
            location: Some(&Location::new("security.toml")),
            next: None,
            status: None,
        },
    )
    .expect("event");
    assert_eq!(whole_file["path"], "security.toml");
    assert_eq!(whole_file.get("line"), None);
    let _error41 = failure_event(
        ErrorCode::InvalidScope,
        "y",
        None,
        &FailureFacts {
            cause: "",
            excerpt: None,
            location: None,
            next: None,
            status: None,
        },
    )
    .unwrap_err();
}

#[test]
fn command_started_shape() {
    let event = command_started("lint", "default").expect("started");
    assert_eq!(event["event"], Value::String("command_started".to_owned()));
    assert_eq!(event["schema"], schema());
    assert_eq!(event["mode"], Value::String("default".to_owned()));
    assert_eq!(event.get("dry_run"), None);
    let _error1 = command_started("lint", "fancy").expect_err("expected an error");
}

#[test]
fn quality_started_records_unsafe_fixes_only_when_set() {
    assert_eq!(
        quality_started("lint", "default", false).expect("started"),
        command_started("lint", "default").expect("started")
    );
    let event = quality_started("lint", "default", true).expect("started");
    assert_eq!(event["unsafe_fixes"], Value::Bool(true));
    let _error2 = quality_started("lint", "fancy", true).expect_err("expected an error");
}

#[test]
fn operation_scope_omitted_before_resolution() {
    let event = operation_event("lint", "resolve", None).expect("op");
    assert_eq!(event.get("scope"), None);
    let scope = vec!["//src/auth/...".to_owned()];
    let scoped = operation_event("lint", "execute", Some(&scope)).expect("op");
    assert_eq!(
        scoped["scope"][0],
        Value::String("//src/auth/...".to_owned())
    );
}

#[test]
fn report_event_shape() {
    let event = report_event("sarif", "out.sarif", true).expect("report");
    assert_eq!(event["event"], Value::String("report".to_owned()));
    assert_eq!(event["format"], Value::String("sarif".to_owned()));
    assert_eq!(event["results_complete"], Value::Bool(true));
    let _error3 = report_event("", "out.sarif", true).expect_err("expected an error");
    let _error4 = report_event("sarif", "", true).expect_err("expected an error");
}

#[test]
fn selection_event_shape() {
    let event = selection_event(DIGEST, DIGEST, DIGEST).expect("selection");
    assert_eq!(event["event"], Value::String("selection".to_owned()));
    assert_eq!(event["setup_id"], Value::String(DIGEST.to_owned()));
    let _error5 = selection_event("nope", DIGEST, DIGEST).expect_err("expected an error");
    let _error6 = selection_event(DIGEST, DIGEST, "nope").expect_err("expected an error");
}

#[test]
fn error_event_never_carries_values() {
    let event = error_event(
        ErrorCode::InvalidArguments,
        "keeps going",
        None,
        Some("--keep_going"),
        None,
    )
    .expect("error");
    assert_eq!(event["flag"], Value::String("--keep_going".to_owned()));
    assert_eq!(event.get("path"), None);
}

#[test]
fn generation_error_event_carries_kind_import_and_fix() {
    let detail = GenerationDetail {
        fix: Some(("app/BUILD.bazel", "# gazelle:dx_ignore_import py x")),
        import: Some("x"),
        kind: Some("unresolved_import"),
        language: "py",
    };
    let event = generation_error_event(
        ErrorCode::GenerationFailed,
        "m",
        Some("app"),
        Some("execute"),
        &detail,
    )
    .expect("error");
    assert_eq!(event["language"], "py");
    assert_eq!(event["kind"], "unresolved_import");
    assert!(event["next"].is_string(), "{event}");
    assert_eq!(event["import"], "x");
    assert_eq!(event["fix"]["path"], "app/BUILD.bazel");
    assert_eq!(event["fix"]["directive"], "# gazelle:dx_ignore_import py x");
    let bare = generation_error_event(
        ErrorCode::GenerationFailed,
        "m",
        None,
        None,
        &GenerationDetail::default(),
    )
    .expect("error");
    assert_eq!(bare.get("kind"), None);
    assert_eq!(bare.get("fix"), None);
}

#[test]
fn error_event_carries_optional_fields() {
    let event = error_event(
        ErrorCode::BazelFailed,
        "build broke",
        Some("src/app.py"),
        None,
        Some("execute"),
    )
    .expect("error");
    assert_eq!(event["path"], Value::String("src/app.py".to_owned()));
    assert_eq!(event["phase"], Value::String("execute".to_owned()));
    assert_eq!(event["cause"], "bazel");
    assert!(event["next"].is_string(), "{event}");
    assert_eq!(event.get("flag"), None);
    let _error8 =
        error_event(ErrorCode::BazelFailed, "", None, None, None).expect_err("expected an error");
    let _error9 = error_event(ErrorCode::BazelFailed, "m", Some("/abs"), None, None)
        .expect_err("expected an error");
    let _error10 = error_event(ErrorCode::BazelFailed, "m", None, Some(""), None)
        .expect_err("expected an error");
    let _error11 = error_event(ErrorCode::BazelFailed, "m", None, None, Some(""))
        .expect_err("expected an error");
}

#[test]
fn finished_counts_render_exactly() {
    let counts = FinishedCounts {
        actions: None,
        changes: Some([0, 2]),
        diagnostics: Some([0, 3, 1]),
        effects: Some([1, 1]),
        findings: None,
        results_complete: Some(true),
        run_id: Some("7-1-abc".to_owned()),
        tests: None,
        ..FinishedCounts::default()
    };
    let event = command_finished(1, &counts);
    assert_eq!(event["exit_code"], Value::from(1i32));
    assert_eq!(event["run_id"], Value::from("7-1-abc"));
    assert_eq!(event["diagnostics"]["warning"], Value::from(3u64));
    assert_eq!(
        event["changes"],
        serde_json::json!({"create": 0u64, "modify": 2u64, "applied": 1u64, "refused": 1u64})
    );
    assert_eq!(event.get("mutations"), None);
    let bare = command_finished(0, &FinishedCounts::default());
    assert_eq!(bare.get("changes"), None);
    assert_eq!(bare.get("run_id"), None);
}

#[test]
fn command_finished_reports_action_counts() {
    let counts = FinishedCounts {
        actions: Some(ActionCounts {
            created: 9,
            disk: 1,
            executed: 4,
            local: 3,
            remote: 2,
            ..ActionCounts::default()
        }),
        ..FinishedCounts::default()
    };
    assert_eq!(
        command_finished(0, &counts)["actions"],
        serde_json::json!({"created": 9u64, "executed": 4u64, "cache_hits": {"disk": 1u64, "remote": 2u64, "local": 3u64}})
    );
    assert_eq!(
        command_finished(0, &FinishedCounts::default()).get("actions"),
        None
    );
    let sum = ActionCounts {
        created: 1,
        disk: 3,
        executed: 2,
        local: 5,
        remote: 4,
        ..ActionCounts::default()
    } + ActionCounts {
        created: 1,
        disk: 1,
        executed: 1,
        local: 1,
        remote: 1,
        ..ActionCounts::default()
    };
    assert_eq!(sum.executed, 3);
    assert_eq!(sum.cached(), 15);
}

#[test]
fn processes_line_follows_bazel_order_and_sums_across_runs() {
    let kinds = |pairs: &[(&str, u64)]| {
        pairs
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1))
            .collect::<BTreeMap<_, _>>()
    };
    let first = ActionCounts {
        process_kinds: kinds(&[
            ("disk cache hit", 500),
            ("linux-sandbox", 400),
            ("worker", 34),
        ]),
        process_total: 934,
        ..ActionCounts::default()
    };
    assert_eq!(
        first.processes_line().as_deref(),
        Some("934 processes: 500 disk cache hit, 400 linux-sandbox, 34 worker.")
    );
    let second = ActionCounts {
        process_kinds: kinds(&[("internal", 6), ("worker", 6)]),
        process_total: 12,
        ..ActionCounts::default()
    };
    let sum = first + second;
    assert_eq!(
        sum.processes_line().as_deref(),
        Some("946 processes: 500 disk cache hit, 6 internal, 400 linux-sandbox, 40 worker.")
    );
    assert_eq!(ActionCounts::default().processes_line(), None);
    let single = ActionCounts {
        process_kinds: kinds(&[("internal", 1)]),
        process_total: 1,
        ..ActionCounts::default()
    };
    assert_eq!(
        single.processes_line().as_deref(),
        Some("1 process: 1 internal.")
    );
    let overlap = ActionCounts {
        process_kinds: kinds(&[
            ("internal", 1),
            ("linux-sandbox", 2),
            ("remote cache hit", 3),
        ]),
        process_total: 2,
        ..ActionCounts::default()
    };
    assert_eq!(
        overlap.processes_line().as_deref(),
        Some("2 processes: 3 remote cache hit, 1 internal, 2 linux-sandbox.")
    );
    let finished = FinishedCounts {
        actions: Some(sum),
        ..FinishedCounts::default()
    };
    assert_eq!(
        command_finished(0, &finished)["actions"]["processes"],
        serde_json::json!({"total": 946u64, "by_kind": {"disk cache hit": 500u64, "internal": 6u64, "linux-sandbox": 400u64, "worker": 40u64}})
    );
}

#[test]
fn finished_renders_bes_url_and_phase_walls() {
    let counts = FinishedCounts {
        bes_url: Some("https://bes.example/invocation/abc".to_owned()),
        phases: vec![
            PhaseWall {
                actions: Some(ActionCounts {
                    process_kinds: [("local".to_owned(), 2u64)].into(),
                    process_total: 2,
                    ..ActionCounts::default()
                }),
                phase: "test".to_owned(),
                wall_ms: 134_000,
                ..PhaseWall::default()
            },
            PhaseWall::new("build".to_owned(), 90, None).with_build(
                Some(1200),
                Some(60),
                vec![MnemonicCpu {
                    cpu_ms: 40,
                    executed: 2,
                    mnemonic: "Rustc".to_owned(),
                }],
            ),
            PhaseWall {
                phase: "lint".to_owned(),
                wall_ms: 5,
                ..PhaseWall::default()
            },
        ],
        ..FinishedCounts::default()
    };
    let event = command_finished(0, &counts);
    assert_eq!(event["bes_url"], "https://bes.example/invocation/abc");
    assert_eq!(
        event["phases"],
        serde_json::json!([
            {"phase": "test", "duration_ms": 134_000u64, "processes": {"total": 2u64, "by_kind": {"local": 2u64}}},
            {"phase": "build", "duration_ms": 90u64, "configured_targets": 1200u64, "critical_path_ms": 60u64, "mnemonics": [{"mnemonic": "Rustc", "cpu_ms": 40u64, "executed": 2u64}]},
            {"phase": "lint", "duration_ms": 5u64},
        ])
    );
    assert_eq!(
        command_finished(0, &FinishedCounts::default()).get("phases"),
        None
    );
}

#[test]
fn finished_findings_render_exact_counts() {
    let mut findings = FindingCounts {
        omitted: 70,
        ..FindingCounts::default()
    };
    let _unused147 = findings.by_tool.insert("ruff".to_owned(), 120);
    let _unused148 = findings.by_rule.insert("E501".to_owned(), 120);
    let counts = FinishedCounts {
        findings: Some(findings),
        ..FinishedCounts::default()
    };
    let event = command_finished(1, &counts);
    assert_eq!(event["findings"]["omitted"], Value::from(70u64));
    assert_eq!(event["findings"]["by_tool"]["ruff"], Value::from(120u64));
    assert_eq!(event["findings"]["by_rule"]["E501"], Value::from(120u64));
}

#[test]
fn finished_changes_render() {
    let counts = FinishedCounts {
        actions: None,
        changes: Some([1, 2]),
        diagnostics: None,
        effects: None,
        findings: None,
        results_complete: None,
        run_id: None,
        tests: None,
        ..FinishedCounts::default()
    };
    let event = command_finished(0, &counts);
    assert_eq!(event["changes"]["create"], Value::from(1u64));
    assert_eq!(event["changes"]["modify"], Value::from(2u64));
    assert_eq!(event["changes"].get("applied"), None);
    assert_eq!(event.get("diagnostics"), None);
}
