use super::{
    CapabilityEvent, EVENTS, OwnedFileEvent, PlanFindingEvent, SCHEMA_MAJOR, SCHEMA_MINOR,
    ServerRss, SlotEvent, StatusEvent, SummaryEvent, capability_event, capability_value,
    command_started, init_plan_event, operation_event, owned_file_event, schema, slot_event,
    status_event, summary_event, with_correlation, write_event,
};
use crate::validation::OutputError;
use serde_json::Value;

#[test]
fn writer_rejects_prose() {
    let mut buf = Vec::new();
    let event = command_started("lint", "default").expect("started");
    write_event(&mut buf, &event).expect("write");
    assert!(buf.ends_with(b"\n"));
    let lines: Vec<Value> = String::from_utf8_lossy(&buf)
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is one JSON event"))
        .collect();
    assert_eq!(lines, [event]);
    let prose = Value::String("Running lint".to_owned());
    assert_eq!(
        write_event(&mut Vec::new(), &prose).expect_err("prose rejected"),
        OutputError::NotAnEvent
    );
}

#[test]
fn writer_and_correlation_reject_objects_without_a_named_event() {
    let nameless = serde_json::json!({"schema": {"major": 3u64}, "event": 7u64});
    assert_eq!(
        write_event(&mut Vec::new(), &nameless).expect_err("event not a string"),
        OutputError::NotAnEvent
    );
    assert_eq!(
        with_correlation(nameless, "run-1").expect_err("event not a string"),
        OutputError::NotAnEvent
    );
}

#[test]
fn writer_rejects_schemaless_object() {
    let fake = serde_json::json!({"event": "command_started"});
    assert_eq!(
        write_event(&mut Vec::new(), &fake).expect_err("no schema"),
        OutputError::NotAnEvent
    );
}

#[test]
fn writer_rejects_unregistered_event() {
    let event = serde_json::json!({
        "schema": {"major": SCHEMA_MAJOR, "minor": SCHEMA_MINOR},
        "event": "not_registered"
    });
    assert_eq!(
        write_event(&mut Vec::new(), &event).expect_err("unregistered"),
        OutputError::UnregisteredEvent {
            event: "not_registered".to_owned()
        }
    );
}

#[test]
fn writer_accepts_every_registered_event() {
    for name in EVENTS {
        let event = serde_json::json!({
            "schema": {"major": SCHEMA_MAJOR, "minor": SCHEMA_MINOR},
            "event": name
        });
        let mut buf = Vec::new();
        write_event(&mut buf, &event).expect(name);
        assert!(buf.ends_with(b"\n"));
    }
}

#[test]
fn capability_event_shape() {
    let capability = CapabilityEvent {
        availability: "available".to_owned(),
        detail: "run lint analysis".to_owned(),
        effect: "apply".to_owned(),
        flags: vec!["--apply".to_owned()],
        name: "lint".to_owned(),
        outputs: vec!["text".to_owned(), "json".to_owned()],
        passthrough: true,
        reports: vec!["sarif".to_owned()],
        scope_policy: "default-//...".to_owned(),
        source: "cli-grammar".to_owned(),
    };
    let event = capability_event(&capability).expect("capability");
    assert_eq!(event["event"], Value::String("capability".to_owned()));
    assert_eq!(event["schema"], schema());
    assert_eq!(event["name"], Value::String("lint".to_owned()));
    assert_eq!(event["flags"][0], Value::String("--apply".to_owned()));
    assert_eq!(
        event,
        capability_value(&capability),
        "the checked entry point must agree with the value builder"
    );
    let mut buf = Vec::new();
    write_event(&mut buf, &event).expect("write");
    let parsed: Value = serde_json::from_slice(&buf).expect("parse");
    assert_eq!(
        parsed["availability"],
        Value::String("available".to_owned())
    );
    let mut with_unknown = event.clone();
    with_unknown["reader_future"] = Value::String("ignored".to_owned());
    assert_eq!(
        with_unknown["name"],
        Value::String("lint".to_owned()),
        "a new field must not move the fields a reader owns"
    );
    let mut bad = capability;
    bad.source = "probed".to_owned();
    let _error12 = capability_event(&bad).expect_err("expected an error");
    bad.source = "cli-grammar".to_owned();
    bad.availability = "maybe".to_owned();
    let _error13 = capability_event(&bad).expect_err("expected an error");
    bad.availability = "available".to_owned();
    bad.name = String::new();
    let _error14 = capability_event(&bad).expect_err("expected an error");
}

#[test]
fn owned_file_event_shape() {
    let file = OwnedFileEvent {
        owns: "lines".to_owned(),
        path: ".gitignore".to_owned(),
        state: "current".to_owned(),
    };
    let event = owned_file_event(&file).expect("owned file");
    assert_eq!(event["event"], "owned_file");
    assert_eq!(event["path"], ".gitignore");
    assert_eq!(event["owns"], "lines");
    assert_eq!(event["state"], "current");
    let mut bad = file;
    bad.state.clear();
    let _error15 = owned_file_event(&bad).expect_err("expected an error");
}

#[test]
fn slot_event_shape() {
    let event = slot_event(&SlotEvent {
        action: "list".to_owned(),
        base: Some("origin/main".to_owned()),
        branch: Some("topic".to_owned()),
        disk_bytes: Some(12),
        holder: None,
        path: "/pool/repo/1".to_owned(),
        reason: None,
        server: false,
        slot: Some(1),
        state: "free".to_owned(),
    })
    .expect("event");
    assert_eq!(event["event"], "slot");
    assert_eq!(event["slot"], 1u64);
    assert_eq!(event["branch"], "topic");
    assert_eq!(event["disk_bytes"], 12u64);
    assert_eq!(event["base"], "origin/main");
    assert_eq!(event.get("holder"), None);
    let unmeasured = slot_event(&SlotEvent {
        action: "list".to_owned(),
        base: None,
        branch: None,
        disk_bytes: None,
        holder: None,
        path: "/pool/repo/1".to_owned(),
        reason: None,
        server: false,
        slot: Some(1),
        state: "free".to_owned(),
    })
    .expect("event");
    assert_eq!(unmeasured.get("disk_bytes"), None);
    assert_eq!(unmeasured.get("base"), None);
    let bad = slot_event(&SlotEvent {
        action: "list".to_owned(),
        base: None,
        branch: None,
        disk_bytes: None,
        holder: None,
        path: String::new(),
        reason: None,
        server: false,
        slot: None,
        state: "free".to_owned(),
    });
    let _error16 = bad.expect_err("expected an error");
}

#[test]
fn summary_event_shape() {
    let event = summary_event(&SummaryEvent {
        cache_free_bytes: Some(0x8000),
        disk_bytes: Some(8192),
        disk_cache_bytes: Some(0x4000),
        memory_available_bytes: Some(0x2000),
        memory_total_bytes: Some(0x10000),
        server_rss: vec![
            ServerRss {
                pid: 7,
                rss_bytes: 4000,
                workspace: Some("/w/a".to_owned()),
            },
            ServerRss {
                pid: 9,
                rss_bytes: 96,
                workspace: None,
            },
        ],
        servers: 3,
        servers_rss_bytes: 4096,
        slots: 2,
    });
    assert_eq!(event["event"], "summary");
    assert_eq!(event["servers"], 3u64);
    assert_eq!(event["servers_rss_bytes"], 4096u64);
    assert_eq!(event["disk_bytes"], 8192u64);
    assert_eq!(event["disk_cache_bytes"], 0x4000u64);
    assert_eq!(event["memory_total_bytes"], 0x10000u64);
    assert_eq!(event["memory_available_bytes"], 0x2000u64);
    assert_eq!(event["cache_free_bytes"], 0x8000u64);
    assert_eq!(
        event["server_rss"],
        serde_json::json!([
            {"pid": 7, "rss_bytes": 4000, "workspace": "/w/a"},
            {"pid": 9, "rss_bytes": 96},
        ])
    );
    let unmeasured = summary_event(&SummaryEvent {
        cache_free_bytes: None,
        disk_bytes: None,
        disk_cache_bytes: None,
        memory_available_bytes: None,
        memory_total_bytes: None,
        server_rss: Vec::new(),
        servers: 0,
        servers_rss_bytes: 0,
        slots: 2,
    });
    for key in [
        "disk_bytes",
        "disk_cache_bytes",
        "memory_total_bytes",
        "memory_available_bytes",
        "cache_free_bytes",
    ] {
        assert_eq!(unmeasured.get(key), None, "{key}");
    }
    assert_eq!(unmeasured["server_rss"], serde_json::json!([]));
    assert_eq!(unmeasured["slots"], 2u64);
}

#[test]
fn init_plan_event_shape() {
    let mut finding = PlanFindingEvent {
        after: "rules_dx floor 0.75.0".to_owned(),
        before: "single_version_override 0.1.0".to_owned(),
        file: "MODULE.bazel".to_owned(),
        hint: "h".to_owned(),
        kind: "override_conflict".to_owned(),
        line: 3,
        strength: "advisory".to_owned(),
        subject: "rules_rust".to_owned(),
    };
    let event = init_plan_event(&finding).expect("event");
    assert_eq!(event["event"], "init_plan");
    assert_eq!(event["schema"], schema());
    assert_eq!(event["line"], 3u64);
    assert_eq!(event["strength"], "advisory");
    assert_eq!(event["path"], "MODULE.bazel");
    assert_eq!(event.get("file"), None);
    finding.line = 0;
    assert_eq!(init_plan_event(&finding).expect("event").get("line"), None);
    finding.strength = "bogus".to_owned();
    let _error17 = init_plan_event(&finding).expect_err("expected an error");
    finding.strength = "hard".to_owned();
    finding.file = String::new();
    let _error18 = init_plan_event(&finding).expect_err("expected an error");
}

#[test]
fn status_event_shape() {
    let event = status_event(&StatusEvent {
        detail: "dx 0.0.0 vs module 0.0.0".to_owned(),
        hint: "dx status".to_owned(),
        name: "pin".to_owned(),
        severity: "info".to_owned(),
    })
    .expect("status");
    assert_eq!(event["event"], Value::String("status".to_owned()));
    assert_eq!(event["schema"], schema());
    assert_eq!(event["name"], Value::String("pin".to_owned()));
    assert_eq!(event["severity"], Value::String("info".to_owned()));
    let mut bad = StatusEvent {
        detail: "d".to_owned(),
        hint: "h".to_owned(),
        name: "pin".to_owned(),
        severity: "bogus".to_owned(),
    };
    let _error19 = status_event(&bad).expect_err("expected an error");
    bad.severity = String::new();
    let _error20 = status_event(&bad).expect_err("expected an error");
    let _error40 = status_event(&StatusEvent {
        detail: "d".to_owned(),
        hint: "h".to_owned(),
        name: String::new(),
        severity: "info".to_owned(),
    })
    .unwrap_err();
    let mut buf = Vec::new();
    write_event(&mut buf, &event).expect("write");
    assert!(buf.ends_with(b"\n"));
}

#[test]
fn correlation_attaches_and_validates() {
    let operation =
        operation_event("run", "execute", Some(&["//app:bin".to_owned()])).expect("operation");
    assert_eq!(operation.get("correlation"), None);
    let correlated = with_correlation(operation, "run://app:bin").expect("correlation");
    assert_eq!(
        correlated["correlation"],
        Value::String("run://app:bin".to_owned())
    );
    assert_eq!(correlated["schema"], schema());
    let mut buf = Vec::new();
    write_event(&mut buf, &correlated).expect("write correlated");
    let parsed: Value = serde_json::from_slice(&buf).expect("parse");
    assert_eq!(
        parsed["correlation"],
        Value::String("run://app:bin".to_owned())
    );
    let update = operation_event("update", "execute", None).expect("op");
    let _error21 = with_correlation(update.clone(), "").expect_err("expected an error");
    let _error22 = with_correlation(update, "has space").expect_err("expected an error");
    let prose = Value::String("Running lint".to_owned());
    let _error23 = with_correlation(prose, "update:cargo").expect_err("expected an error");
}

#[test]
fn schema_is_four_seven_with_forward_compat() {
    assert_eq!(SCHEMA_MAJOR, 4);
    assert_eq!(SCHEMA_MINOR, 7);
    assert_eq!(schema(), serde_json::json!({"major": 4u64, "minor": 7u64}));
    assert!(!EVENTS.contains(&"test_case"));
    assert!(!EVENTS.contains(&"mutation"));
    let correlated = with_correlation(
        operation_event("run", "execute", None).expect("op"),
        "run://a:bin",
    )
    .expect("correlation");
    let reparsed: serde_json::Map<String, Value> = serde_json::from_value(correlated).expect("map");
    assert_eq!(
        reparsed.get("command"),
        Some(&Value::String("run".to_owned()))
    );
    assert_eq!(
        reparsed.get("correlation"),
        Some(&Value::String("run://a:bin".to_owned()))
    );
    let bare = operation_event("run", "execute", None).expect("bare");
    assert_eq!(bare.get("correlation"), None);
}
