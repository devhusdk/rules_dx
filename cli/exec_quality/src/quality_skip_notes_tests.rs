use super::{listed_labels, note_lines, read_skip_notes, skip_notice, unchecked_notes};
use crate::results::{Checked, SkipNotes, collect_results};
use dx_exec_core::common::read_output_events;
use dx_exec_quality_testing::LAST_EVENT;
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
fn a_long_list_of_unchecked_targets_is_cut_short_and_counted() {
    let labels: Vec<String> = (0..12).map(|number| format!("//p:t{number:02}")).collect();
    for (count, expected) in [
        (1, "//p:t00".to_owned()),
        (10, labels[..10].join(" ")),
        (
            12,
            format!(
                "{} and 2 more (--output=json lists all)",
                labels[..10].join(" ")
            ),
        ),
    ] {
        assert_eq!(listed_labels(&labels[..count]), expected, "{count}");
    }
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

fn typecheck_run(dir: &Path, outputs: &[(&str, &str, &str)]) -> dx_bep::OutputEvents {
    let mut lines = Vec::new();
    for (label, group, variable) in outputs {
        let files: Vec<serde_json::Value> = dx_testing::env_files(variable)
            .iter()
            .map(|file| serde_json::json!({"uri": format!("file://{}", file.display())}))
            .collect();
        lines.push(
            serde_json::json!({"id": {"namedSet": {"id": group}}, "namedSetOfFiles": {"files": files}})
                .to_string(),
        );
        lines.push(
            serde_json::json!({
                "id": {"targetCompleted": {"label": label, "aspect": "//q:a.bzl%real_zig_typecheck_aspect"}},
                "completed": {"success": true, "outputGroup": [{"name": group, "fileSets": [{"id": group}]}]},
            })
            .to_string(),
        );
    }
    lines.push(LAST_EVENT.to_owned());
    let bep = dir.join("events.bin");
    fs::write(
        &bep,
        dx_bep_testing::encode_stream(&lines.join("\n")).expect("encode"),
    )
    .expect("bep");
    read_output_events(&bep).expect("events")
}

fn printed_notes(outputs: &[(&str, &str, &str)]) -> Vec<String> {
    let dir = dx_test_scratch::tempdir("dx-exec-quality-");
    let events = typecheck_run(dir.path(), outputs);
    let foreign = dx_bep::Foreign::default();
    let collected = collect_results(&events, &foreign, "dx_results", dir.path(), &|| None)
        .expect("valid results");
    assert_eq!(collected.problems, Vec::<String>::new());
    note_lines(&unchecked_notes(
        read_skip_notes(&events, &foreign, dir.path()).expect("notes"),
        &collected.checked,
    ))
}

#[test]
fn a_zig_library_is_noted_only_when_no_test_in_the_run_checks_its_file() {
    let library = (
        "//zig/tests/fixtures/hello:greet",
        "dx_skips",
        "DX_TEST_ZIG_NOTES",
    );
    let test = (
        "//zig/tests/fixtures/hello:greet_test",
        "dx_results",
        "DX_TEST_ZIG_RESULTS",
    );
    assert_eq!(printed_notes(&[library]).len(), 1);
    assert_eq!(printed_notes(&[library, test]), Vec::<String>::new());
}

#[test]
fn a_note_keeps_the_files_its_tool_did_not_check() {
    let pair = |tool: &str, path: &str| (tool.to_owned(), path.to_owned());
    let checked = Checked::from([
        pair("zig", "a.zig"),
        pair("zig_fmt", "b.zig"),
        pair("hlint", "c.hs"),
    ]);
    for (note, want) in [
        (
            "zig on a.zig b.zig: skipped, why: so",
            Some("zig on b.zig: skipped, why: so"),
        ),
        ("zig on a.zig: skipped, why", None),
        (
            "hlint: skipped, unsupported on c.hs",
            Some("hlint: skipped, unsupported on c.hs"),
        ),
    ] {
        let notes = SkipNotes::from([("//a:a".to_owned(), [note.to_owned()].into())]);
        assert_eq!(
            note_lines(&unchecked_notes(notes, &checked)),
            want.map(str::to_owned).into_iter().collect::<Vec<_>>(),
            "{note}"
        );
    }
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
