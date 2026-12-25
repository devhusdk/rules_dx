use super::{note_lines, read_skip_notes, skip_notice};
use crate::results::SkipNotes;
use dx_exec_core::common::read_output_events;
use std::fs;
use std::path::Path;

fn target(label: &str, set: &str) -> [String; 1] {
    [serde_json::json!({
        "id": {"targetCompleted": {"label": label, "aspect": "//q:a.bzl%real_lint_aspect"}},
        "completed": {"success": true, "outputGroup": [{"name": "dx_skips", "fileSets": [{"id": set}]}]},
    })
    .to_string()]
}

fn named_set(dir: &Path, set: &str, text: &str) -> String {
    let file = dir.join(format!("{set}.txt"));
    fs::write(&file, text).expect("note file");
    serde_json::json!({
        "id": {"namedSet": {"id": set}},
        "namedSetOfFiles": {"files": [{"uri": format!("file://{}", file.display())}]},
    })
    .to_string()
}

#[test]
fn a_tool_dropped_by_two_targets_is_noted_once() {
    let dir = dx_test_scratch::tempdir("dx-exec-quality-");
    let note = "hlint: skipped, no pinned artifact for this execution platform (unsupported on macos_arm64)\n";
    let mut lines = vec![
        named_set(dir.path(), "1", note),
        named_set(dir.path(), "2", note),
    ];
    lines.extend(target("//a:a", "1"));
    lines.extend(target("//b:b", "2"));
    let bep = dir.path().join("events.bin");
    fs::write(
        &bep,
        dx_bep_testing::encode_stream(&lines.join("\n")).expect("encode"),
    )
    .expect("bep");
    let notes = read_skip_notes(
        &read_output_events(&bep).expect("events"),
        &dx_bep::Foreign::default(),
        dir.path(),
    )
    .expect("notes");
    let line = note.trim_end().to_owned();
    assert_eq!(
        notes,
        SkipNotes::from([
            ("//a:a".to_owned(), [line.clone()].into()),
            ("//b:b".to_owned(), [line.clone()].into()),
        ])
    );
    assert_eq!(note_lines(&notes), vec![line]);
}

#[test]
fn a_foreign_aspect_s_skip_notes_are_left_out() {
    let dir = dx_test_scratch::tempdir("dx-exec-quality-");
    let note = "hlint: skipped, no pinned artifact for this execution platform\n";
    let mut lines = vec![named_set(dir.path(), "1", note)];
    lines.extend(target("//a:a", "1"));
    let bep = dir.path().join("events.bin");
    fs::write(
        &bep,
        dx_bep_testing::encode_stream(&lines.join("\n")).expect("encode"),
    )
    .expect("bep");
    let foreign = dx_bep::Foreign {
        aspects: ["q:a.bzl%real_lint_aspect".to_owned()].into(),
        ..dx_bep::Foreign::default()
    };
    let events = read_output_events(&bep).expect("events");
    assert_eq!(
        read_skip_notes(&events, &foreign, dir.path()).expect("notes"),
        SkipNotes::new()
    );
}

#[test]
fn a_skip_note_becomes_a_tool_skipped_notice() {
    let note = "hlint: skipped, no pinned artifact for this execution platform";
    let event = dx_output::notice_event(&skip_notice("lint", note)).expect("valid notice");
    assert_eq!(event["code"], "tool_skipped");
    assert_eq!(event["severity"], "warning");
    assert_eq!(event["related_command"], "lint");
    assert_eq!(event["message"], note);
}
