use super::support::parsed;
use std::path::PathBuf;

use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_worktree::ops::{Capacity, Listing, Row, State, Warning};

use super::support::{built, capacity};
use crate::list::{list_events, list_lines};

fn listing(disk: Option<u64>) -> Listing {
    Listing::new(
        capacity(),
        disk,
        None,
        vec![built(|item1: &mut Row| {
            item1.slot = Some(1);
            item1.path = PathBuf::from("/path");
            item1.branch = Some("b".to_owned());
            item1.holder = None;
            item1.state = State::Free;
            item1.reason = None;
            item1.server = false;
            item1.busy = false;
            item1.disk_bytes = disk;
            item1.prunable = false;
        })],
        Vec::new(),
    )
}

#[test]
fn list_prints_its_warnings_before_the_slots() {
    let mut listing = listing(None);
    listing.warnings.push(Warning::new(
        NoticeCode::Error(ErrorCode::RecordUnreadable),
        "slot 2 has a broken record".to_owned(),
    ));
    assert_eq!(
        list_lines(&listing).first().map(String::as_str),
        Some("dx worktree: slot 2 has a broken record")
    );
    let mut out = Vec::new();
    assert!(list_events(&mut out, &parsed(&["worktree", "list"]), &listing).is_ok());
    let text = String::from_utf8(out).expect("utf8");
    let first: serde_json::Value =
        serde_json::from_str(text.lines().next().expect("notice")).expect("json");
    assert_eq!(first["event"], "notice");
    assert_eq!(first["code"], "record_unreadable");
    assert_eq!(first["message"], "slot 2 has a broken record");
}

#[test]
fn list_json_measures_the_disk_cache_only_with_disk() {
    let measured = |disk: Option<u64>| {
        let mut out = Vec::new();
        let listing = Listing::new(Capacity::default(), disk, disk, Vec::new(), Vec::new());
        assert!(list_events(&mut out, &parsed(&["worktree", "list"]), &listing).is_ok());
        let text = String::from_utf8(out).expect("utf8");
        serde_json::from_str::<serde_json::Value>(text.lines().last().expect("summary"))
            .expect("json")
    };
    assert!(measured(None).get("disk_cache_bytes").is_none());
    assert_eq!(measured(Some(8192))["disk_cache_bytes"], 8192u64);
}

#[test]
fn list_json_summary_reports_capacity() {
    let mut out = Vec::new();
    assert!(list_events(&mut out, &parsed(&["worktree", "list"]), &listing(None)).is_ok());
    let text = String::from_utf8(out).expect("utf8");
    let event: serde_json::Value =
        serde_json::from_str(text.lines().last().expect("summary")).expect("json");
    assert_eq!(event["event"], "summary");
    assert_eq!(event["slots"], 1u64);
    assert_eq!(event["servers"], 1u64);
    assert_eq!(event["servers_rss_bytes"], 1024u64);
    assert_eq!(event["memory_total_bytes"], 30u64 << 30i32);
    assert_eq!(event["memory_available_bytes"], 12u64 << 30i32);
    assert_eq!(event["cache_free_bytes"], 40u64 << 30i32);
    assert_eq!(
        event["server_rss"],
        serde_json::json!([{"pid": 9, "rss_bytes": 1024, "workspace": "/path"}])
    );
}

#[test]
fn list_lines_show_a_dash_and_no_disk_total_without_disk() {
    let lines = list_lines(&listing(None));
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("\t-\t/path"), "{}", lines[0]);
    assert_eq!(lines[1], "1 bazel server(s) running, 1.0 KiB resident");
}

#[test]
fn list_lines_show_sizes_and_the_disk_total_with_disk() {
    let lines = list_lines(&listing(Some(8192)));
    assert!(lines[0].contains("\t8.0 KiB\t/path"), "{}", lines[0]);
    assert_eq!(
        lines[1],
        "1 bazel server(s) running, 1.0 KiB resident, 8.0 KiB across slots"
    );
}
