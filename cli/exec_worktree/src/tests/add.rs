use dx_error::notice::NoticeCode;
use dx_output::SummaryEvent;
use dx_worktree::ops::{Added, Warning};

use super::support::{added, capacity, parsed, with};
use crate::add::add_output;
use crate::event::{finish, start, summary};
use crate::invocation::path_only_output;

pub(super) fn add_summary() -> SummaryEvent {
    summary(2, &capacity(), None, None)
}

pub(super) fn render(words: &[&str]) -> (String, String) {
    let invocation = parsed(words);
    let mut out = Vec::new();
    let mut err = Vec::new();
    add_output(
        &mut out,
        &mut err,
        &invocation,
        "x",
        &added(),
        &add_summary(),
    )
    .expect("output");
    (
        String::from_utf8(out).expect("utf8"),
        String::from_utf8(err).expect("utf8"),
    )
}

#[test]
fn add_json_emits_a_warning_notice_before_the_slot() {
    let (text, stderr) = render(&["worktree", "add", "x", "--output=json"]);
    assert_eq!(stderr, "");
    let events: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .collect();
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event["event"].as_str().expect("event"))
        .collect();
    assert_eq!(
        kinds,
        ["command_started", "notice", "slot", "summary"],
        "{text}"
    );
    assert_eq!(events[1]["severity"], "warning");
    assert_eq!(events[1]["code"], "fetch_failed");
    assert_eq!(
        events[1]["message"],
        "cannot fetch origin, using local refs: offline"
    );
    assert_eq!(events[2]["action"], "add");
    assert_eq!(events[2]["state"], "held");
    assert_eq!(events[2]["base"], "origin/main");
    assert_eq!(events[3]["slots"], 2u64);
    assert_eq!(events[3]["servers"], 1u64);
    assert_eq!(events[3]["servers_rss_bytes"], 1024u64);
    assert_eq!(events[3]["memory_total_bytes"], 30u64 << 30i32);
    assert_eq!(events[3]["memory_available_bytes"], 12u64 << 30i32);
    assert_eq!(events[3]["cache_free_bytes"], 40u64 << 30i32);
    assert_eq!(
        events[3]["server_rss"],
        serde_json::json!([{"pid": 9, "rss_bytes": 1024, "workspace": "/path"}])
    );
}

#[test]
fn add_without_a_new_branch_shows_no_base() {
    let reused = with(added(), |item0: &mut Added| {
        item0.reused = true;
        item0.base = None;
        item0.warnings = Vec::new();
    });
    let mut out = Vec::new();
    let mut err = Vec::new();
    let invocation = parsed(&["worktree", "add", "x"]);
    add_output(
        &mut out,
        &mut err,
        &invocation,
        "x",
        &reused,
        &add_summary(),
    )
    .expect("output");
    assert_eq!(
        String::from_utf8(out).expect("utf8"),
        "dx worktree: x is in slot 3 at /cache/slots/3\n"
    );
    let mut json_out = Vec::new();
    let json_invocation = parsed(&["worktree", "add", "x", "--output=json"]);
    add_output(
        &mut json_out,
        &mut err,
        &json_invocation,
        "x",
        &reused,
        &add_summary(),
    )
    .expect("output");
    let text = String::from_utf8(json_out).expect("utf8");
    let slot: serde_json::Value = text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("json"))
        .find(|event| event["event"] == "slot")
        .expect("slot");
    assert_eq!(slot["event"], "slot");
    assert!(slot.get("base").is_none(), "{text}");
    let mut path_out = Vec::new();
    let path_invocation = parsed(&["worktree", "add", "x", "--path-only"]);
    add_output(
        &mut path_out,
        &mut err,
        &path_invocation,
        "x",
        &reused,
        &add_summary(),
    )
    .expect("output");
    assert_eq!(
        String::from_utf8(path_out).expect("utf8"),
        "/cache/slots/3\n"
    );
    assert_eq!(String::from_utf8(err).expect("utf8"), "");
}

#[test]
fn add_path_only_under_json_prints_only_the_path() {
    let json = parsed(&["worktree", "add", "x", "--path-only", "--output=json"]);
    let invocation = path_only_output(&json);
    let mut out = Vec::new();
    let mut err = Vec::new();
    start(&mut out, &invocation, "default").expect("start");
    add_output(
        &mut out,
        &mut err,
        &invocation,
        "x",
        &added(),
        &add_summary(),
    )
    .expect("output");
    assert_eq!(finish(&mut out, &invocation, 0i32), 0i32);
    assert_eq!(String::from_utf8(out).expect("utf8"), "/cache/slots/3\n");
    assert_eq!(
        String::from_utf8(err).expect("utf8"),
        "dx worktree: cannot fetch origin, using local refs: offline\n\
         dx worktree: started x from origin/main\n"
    );
}

#[test]
fn add_text_prints_the_warning_before_the_slot_line() {
    let (text, stderr) = render(&["worktree", "add", "x"]);
    assert_eq!(stderr, "");
    assert_eq!(
        text,
        "dx worktree: cannot fetch origin, using local refs: offline\n\
         dx worktree: started x from origin/main\n\
         dx worktree: x is in slot 3 at /cache/slots/3\n"
    );
}

#[test]
fn add_path_prints_the_path_and_warns_on_stderr() {
    let (text, stderr) = render(&["worktree", "add", "x", "--path-only"]);
    assert_eq!(text, "/cache/slots/3\n");
    assert_eq!(
        stderr,
        "dx worktree: cannot fetch origin, using local refs: offline\n\
         dx worktree: started x from origin/main\n"
    );
}

#[test]
fn add_path_writes_every_warning_to_stderr_in_order() {
    let invocation = parsed(&["worktree", "add", "x", "--path-only"]);
    let mut added = added();
    added.warnings.push(Warning::new(
        NoticeCode::DiskLow,
        "low disk: 1 GiB free; removed 2 output bases; 9 GiB free now".to_owned(),
    ));
    let mut out = Vec::new();
    let mut err = Vec::new();
    add_output(&mut out, &mut err, &invocation, "x", &added, &add_summary()).expect("output");
    assert_eq!(String::from_utf8(out).expect("utf8"), "/cache/slots/3\n");
    assert_eq!(
        String::from_utf8(err).expect("utf8"),
        "dx worktree: cannot fetch origin, using local refs: offline\n\
         dx worktree: low disk: 1 GiB free; removed 2 output bases; 9 GiB free now\n\
         dx worktree: started x from origin/main\n"
    );
}
