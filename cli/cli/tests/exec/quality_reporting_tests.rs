use super::test_support::{
    Harness, applied_change, change_effects, event, events_of_kind, json_events, refused_change,
};
use dx_digest::blake3 as digest;
use dx_testing::cli::{next_steps, stderr_diagnostics};
use quality_result::assert_all_equal;
use quality_result::proto;
use quality_result::proto::FileSnapshot;
use std::path::Path;
use std::{fs, io};

#[test]
fn json_clean_check_succeeds() {
    let mut harness = Harness::new("json-clean");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 0i32);
    let events = json_events(&out);
    assert_eq!(
        event(&events, "command_finished")["exit_code"],
        serde_json::json!(0i32)
    );
}

struct SnapshotCase {
    name: &'static str,
    bytes: &'static [u8],
    change: fn(&Path),
    message: String,
    next: &'static str,
}

#[test]
fn sarif_snapshot_failures_name_their_cause_and_fix() {
    let cases = [
        SnapshotCase {
            name: "sarif-unreadable",
            bytes: b"x = 1\n",
            change: |path| fs::remove_file(path).expect("remove"),
            message: format!(
                "failed to render SARIF report: cannot read src/a.py: {}",
                io::Error::from_raw_os_error(2i32)
            ),
            next: "make the source file readable, or run the command again if it was removed.",
        },
        SnapshotCase {
            name: "sarif-stale",
            bytes: b"x = 1\n",
            change: |path| fs::write(path, "changed = true\n").expect("rewrite"),
            message: "failed to render SARIF report: src/a.py changed after the tools read it"
                .to_owned(),
            next: "a source file changed while dx ran; run the command again.",
        },
        SnapshotCase {
            name: "sarif-nonutf8",
            bytes: b"x = 1\n\xff",
            change: |_| {},
            message:
                "failed to render SARIF report: src/a.py is not UTF-8 (invalid byte at offset 6)"
                    .to_owned(),
            next: "save the source file as UTF-8, or drop the SARIF report, and run the command again.",
        },
    ];
    for SnapshotCase {
        name,
        bytes,
        change,
        message,
        next,
    } in cases
    {
        let mut harness = Harness::new(name);
        let source = harness.workspace.join("src/a.py");
        fs::create_dir_all(harness.workspace.join("src")).expect("dirs");
        fs::write(&source, bytes).expect("source");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![Harness::diagnostic("unused", false)], vec![]),
        ));
        change(&source);
        let (code, _, err) = harness.run(&["lint", "--output=text", "--report=sarif=out.sarif"]);
        assert_eq!(code, 1i32, "{name}");
        assert_eq!(
            (stderr_diagnostics(&err), next_steps(&err)),
            (vec![("report_failed", message.as_str())], vec![next]),
            "{name}: {err}"
        );
    }
}

#[test]
fn sarif_stdout_report_owns_stdout() {
    let mut harness = Harness::new("sarif-stdout");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![Harness::diagnostic("unused", false)], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "--output=text", "--report=sarif=-"]);
    assert_eq!(code, 1i32);
    let sarif: serde_json::Value =
        serde_json::from_str(&out).expect("stdout is one SARIF document");
    assert_eq!(sarif["version"], "2.1.0");
    let results = sarif["runs"][0]["results"].as_array().expect("results");
    let messages: Vec<&serde_json::Value> = results
        .iter()
        .map(|result| &result["message"]["text"])
        .collect();
    assert_eq!(messages, [&serde_json::json!("unused")]);
    assert_eq!(err, "src/a.py:1:1: warning: unused [lint-tool/rule]\n");
}

#[test]
fn json_report_write_failure_emits_error() {
    let mut harness = Harness::new("report-write-fail");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, err) =
        harness.run(&["lint", "--output=json", "--report=sarif=nodir/out.sarif"]);
    assert_eq!(code, 1i32);
    let parent = harness.workspace.join("nodir");
    let message = format!(
        "failed to write sarif report to {}: parent directory {} does not exist",
        parent.join("out.sarif").display(),
        parent.display()
    );
    assert_eq!(
        stderr_diagnostics(&err),
        [("report_failed", message.as_str())]
    );
    let events = json_events(&out);
    assert_eq!(
        event(&events, "error")["code"],
        serde_json::json!("report_failed")
    );
}

#[test]
fn json_file_report_emits_report_event() {
    let mut harness = Harness::new("report-ok");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, _) = harness.run(&["lint", "--output=json", "--report=sarif=out.sarif"]);
    assert_eq!(code, 0i32);
    let events = json_events(&out);
    let report = event(&events, "report");
    assert_eq!(report["format"], serde_json::json!("sarif"));
    assert!(harness.workspace.join("out.sarif").exists());
}

#[test]
fn diff_file_report_notes_to_stderr() {
    let mut harness = Harness::new("diff-report");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, _, err) = harness.run(&["lint", "--diff", "--report=sarif=out.sarif"]);
    assert_eq!(code, 0i32);
    assert_eq!(err, "Wrote sarif report to out.sarif.\n");
    assert!(harness.workspace.join("out.sarif").exists());
}

#[test]
fn unknown_tool_finding_fails_sarif_render() {
    let mut harness = Harness::new("unknown-tool");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(
            vec![Harness::diagnostic_with(
                i32::from(proto::Severity::Warning),
                "other-tool",
                "src/a.py",
                "stray",
                false,
            )],
            vec![],
        ),
    ));
    let (code, out, err) = harness.run(&["lint", "--output=json", "--report=sarif=out.sarif"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        (stderr_diagnostics(&err), next_steps(&err)),
        (
            vec![(
                "report_failed",
                "failed to render SARIF report: finding references unknown tool \"other-tool\""
            )],
            vec!["dx built an inconsistent report; file a dx bug with the error above."]
        ),
        "{err}"
    );
    let events = json_events(&out);
    assert_eq!(
        event(&events, "error")["code"],
        serde_json::json!("report_failed")
    );
}

#[test]
fn json_check_and_default_emit_identical_change_with_byte_equality() {
    fn changes(out: &str) -> Vec<serde_json::Value> {
        json_events(out)
            .into_iter()
            .filter(|event| event["event"] == serde_json::json!("change"))
            .collect()
    }
    let check = Harness::umbrella_findings("json-change-check");
    let (check_code, check_out, _) = check.run(&["lint", "--output=json", "--include-edits"]);
    assert_eq!(check_code, 1i32);
    assert_eq!(
        fs::read(check.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    let check_changes = changes(&check_out);
    assert_eq!(check_changes.len(), 1);
    let default = Harness::umbrella_findings("json-change-default");
    let (default_code, default_out, _) = default.run(&["lint", "--output=json", "--include-edits"]);
    assert_eq!(default_code, 1i32);
    assert_eq!(
        fs::read(default.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    let default_changes = changes(&default_out);
    assert_eq!(default_changes, check_changes);
    let applied = Harness::umbrella_findings("json-change-apply");
    let (apply_code, apply_out, _) =
        applied.run(&["lint", "--apply", "--output=json", "--include-edits"]);
    assert_eq!(apply_code, 0i32);
    assert_eq!(
        fs::read(applied.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n"
    );
    let change = &check_changes[0];
    assert_eq!(change["path"], serde_json::json!("src/a.py"));
    assert_eq!(change["kind"], serde_json::json!("modify"));
    let original = b"x = 1\n";
    let expected_digest = dx_digest::to_hex(&digest(original));
    assert_eq!(change["source_digest"], serde_json::json!(expected_digest));
    let edits = change["edits"].as_array().expect("edits");
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0]["start_byte"], serde_json::json!(0i32));
    assert_eq!(edits[0]["end_byte"], serde_json::json!(1i32));
    assert_eq!(edits[0]["replacement"], serde_json::json!("y"));
    assert_eq!(change["effect"], serde_json::json!("proposed"));
    let mut applied_change = changes(&apply_out).remove(0);
    assert_eq!(applied_change["effect"], serde_json::json!("applied"));
    applied_change["effect"] = serde_json::json!("proposed");
    assert_eq!(&applied_change, change, "apply only changes the effect");
    let (_, compact_out, _) = check.run(&["lint", "--output=json"]);
    let compact = changes(&compact_out);
    assert_eq!(compact.len(), 1);
    assert_eq!(compact[0]["edit_count"], serde_json::json!(1i32));
    assert!(compact[0].get("edits").is_none());
    assert!(compact[0].get("source_digest").is_none());
    assert!(
        json_events(&compact_out)
            .iter()
            .all(|event| event.get("edits").is_none()),
        "{compact_out}"
    );
}

#[test]
fn diff_check_and_default_emit_identical_patch_with_byte_equality() {
    let check = Harness::umbrella_findings("diff-patch-check");
    let (check_code, check_out, _) = check.run(&["lint", "--diff"]);
    assert_eq!(check_code, 1i32);
    assert_eq!(
        fs::read(check.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        check.seen_env.borrow().len(),
        1,
        "diff check must launch Bazel exactly once, no rerun"
    );
    let default = Harness::umbrella_findings("diff-patch-default");
    let (default_code, default_out, _) = default.run(&["lint", "--diff"]);
    assert_eq!(default_code, 1i32);
    assert_eq!(
        fs::read(default.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        default.seen_env.borrow().len(),
        1,
        "diff default must launch Bazel exactly once, no rerun"
    );
    assert_eq!(
        default_out, check_out,
        "diff check and default must emit byte-identical patches"
    );
    let patch = dx_diff::render_patch(&[dx_diff::FilePatch {
        candidate: "y = 1\n",
        kind: dx_diff::PatchKind::Modify,
        original: "x = 1\n",
        path: "src/a.py",
    }])
    .expect("patch");
    assert_eq!(check_out, patch);
}

#[test]
fn apply_mode_applies_in_sorted_path_order_despite_reversed_arrival() {
    let mut harness = Harness::new("sorted-apply-order");
    harness.write_source("src/a.py", "x = 1\n");
    harness.write_source("src/b.py", "a = 1\n");
    harness.write_source("src/c.py", "m = 1\n");
    let original_a = fs::read(harness.workspace.join("src/a.py")).expect("source");
    let original_b = fs::read(harness.workspace.join("src/b.py")).expect("source");
    let original_c = fs::read(harness.workspace.join("src/c.py")).expect("source");
    let change_a = Harness::replacement_at(
        "src/a.py",
        digest(&original_a).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 1,
            replacement: b"y".to_vec(),
        }],
    );
    let change_b = Harness::replacement_at(
        "src/b.py",
        digest(&original_b).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 1,
            replacement: b"b".to_vec(),
        }],
    );
    let change_c = Harness::replacement_at(
        "src/c.py",
        digest(&original_c).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 1,
            replacement: b"z".to_vec(),
        }],
    );
    let bytes = Harness::result_full(
        vec![
            Harness::diagnostic("unused", true),
            Harness::diagnostic_with(
                i32::from(proto::Severity::Warning),
                "lint-tool",
                "src/b.py",
                "unused",
                true,
            ),
            Harness::diagnostic_with(
                i32::from(proto::Severity::Warning),
                "lint-tool",
                "src/c.py",
                "unused",
                true,
            ),
        ],
        vec![],
        vec![change_c, change_b, change_a],
        vec![
            FileSnapshot {
                path: "src/a.py".to_owned(),
                digest: digest(&original_a).to_vec(),
            },
            FileSnapshot {
                path: "src/b.py".to_owned(),
                digest: digest(&original_b).to_vec(),
            },
            FileSnapshot {
                path: "src/c.py".to_owned(),
                digest: digest(&original_c).to_vec(),
            },
        ],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 0i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/b.py")).expect("source"),
        b"b = 1\n"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/c.py")).expect("source"),
        b"z = 1\n"
    );
    let events = json_events(&out);
    let changes = events_of_kind(&events, "change");
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[0]["path"], serde_json::json!("src/a.py"));
    assert_eq!(changes[1]["path"], serde_json::json!("src/b.py"));
    assert_eq!(changes[2]["path"], serde_json::json!("src/c.py"));
    for change in &changes {
        assert_eq!(change["effect"], serde_json::json!("applied"));
    }
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "sorted apply must launch Bazel exactly once, no rerun"
    );
}

#[test]
fn apply_depends_on_bytes_not_git_status() {
    let statuses = ["tracked", "modified", "staged", "untracked"];
    let mut digests = Vec::with_capacity(statuses.len());
    for status in statuses {
        let mut harness = Harness::new(&format!("git-status-{status}"));
        harness.write_source("src/a.py", "x = 1\n");
        harness.write_source(".git/HEAD", "ref: refs/heads/main\n");
        harness.write_source(&format!(".git/status-{status}"), status);
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(
                vec![Harness::diagnostic("unused", true)],
                vec![harness.replacement(b"y")],
            ),
        ));
        let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
        assert_eq!(code, 0i32, "{status}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"y = 1\n",
            "{status}"
        );
        assert_eq!(
            harness.seen_env.borrow().len(),
            1,
            "{status}: apply must launch Bazel exactly once, no rerun"
        );
        assert_eq!(
            fs::read(harness.workspace.join(".git/HEAD")).expect("git head"),
            b"ref: refs/heads/main\n",
            "{status}"
        );
        assert_eq!(
            fs::read(harness.workspace.join(format!(".git/status-{status}")))
                .expect("git status marker"),
            status.as_bytes(),
            "{status}"
        );
        let events = json_events(&out);
        let change = event(&events, "change");
        assert_eq!(change["path"], serde_json::json!("src/a.py"));
        digests.push(change["source_digest"].clone());
    }
    assert_all_equal(&digests);
    let mut stale = Harness::new("git-status-stale");
    stale.write_source("src/a.py", "x = 1\n");
    stale.write_source(".git/HEAD", "ref: refs/heads/main\n");
    stale.write_source(".git/status-staged", "staged");
    let bytes = stale.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![stale.replacement(b"y")],
    );
    drop(stale.results.insert("//test:corpus".to_owned(), bytes));
    stale.write_source("src/a.py", "z = 2\n");
    let (code, out, _) = stale.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        change_effects(&out),
        [refused_change("src/a.py", "stale_source")]
    );
    assert_eq!(
        fs::read(stale.workspace.join("src/a.py")).expect("source"),
        b"z = 2\n"
    );
}

#[test]
fn invalid_edits_in_one_file_do_not_block_valid_sibling() {
    let mut harness = Harness::new("invalid-edits-sibling");
    harness.write_source("src/a.py", "x = 1\n");
    harness.write_source("src/b.py", "a = 1\n");
    let original_a = fs::read(harness.workspace.join("src/a.py")).expect("source");
    let original_b = fs::read(harness.workspace.join("src/b.py")).expect("source");
    let change_a = Harness::replacement_at(
        "src/a.py",
        digest(&original_a).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 1,
            replacement: b"y".to_vec(),
        }],
    );
    let change_b = Harness::replacement_at(
        "src/b.py",
        digest(&original_b).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 100,
            replacement: b"x".to_vec(),
        }],
    );
    let bytes = Harness::result_full(
        vec![
            Harness::diagnostic("unused", true),
            Harness::diagnostic_with(
                i32::from(proto::Severity::Warning),
                "lint-tool",
                "src/b.py",
                "unused",
                true,
            ),
        ],
        vec![],
        vec![change_a, change_b],
        vec![
            FileSnapshot {
                path: "src/a.py".to_owned(),
                digest: digest(&original_a).to_vec(),
            },
            FileSnapshot {
                path: "src/b.py".to_owned(),
                digest: digest(&original_b).to_vec(),
            },
        ],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/b.py")).expect("source"),
        original_b
    );
    assert_eq!(
        change_effects(&out),
        [
            applied_change("src/a.py"),
            refused_change("src/b.py", "invalid_edits")
        ]
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "invalid sibling must launch Bazel exactly once, no rerun"
    );
}

#[test]
fn alias_reports_are_rejected_before_any_write() {
    let mut harness = Harness::new("report-alias-collision");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, _, err) = harness.run(&[
        "lint",
        "--output=text",
        "--report=sarif=out.sarif",
        "--report=sarif=./out.sarif",
    ]);
    assert_eq!(code, 2i32, "{err}");
    let refusal = format!(
        "dx: conflicting reports sarif=out.sarif and sarif=./out.sarif resolve to the same file {}: use distinct destinations",
        harness.workspace.join("out.sarif").display()
    );
    assert_eq!(err.lines().next(), Some(refusal.as_str()), "{err}");
    assert!(!harness.workspace.join("out.sarif").exists());
    assert_eq!(
        harness.seen_env.borrow().len(),
        0,
        "a colliding plan must not launch Bazel"
    );
}

#[test]
fn unwritable_report_destination_fails_with_cause() {
    let mut harness = Harness::new("report-unwritable");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let name = format!("{}.sarif", "x".repeat(300));
    let (code, _, err) = harness.run(&["lint", "--output=text", &format!("--report=sarif={name}")]);
    assert_eq!(code, 1i32, "{err}");
    let destination = harness.workspace.join(&name);
    let too_long = fs::File::create(&destination).expect_err("the name is too long");
    let message = format!(
        "failed to write sarif report to {}: {too_long}",
        destination.display()
    );
    assert_eq!(
        (stderr_diagnostics(&err), next_steps(&err)),
        (
            vec![("report_failed", message.as_str())],
            vec!["pick a shorter or valid report file name and run the command again."]
        ),
        "{err}"
    );
}

#[test]
#[cfg(unix)]
fn failed_report_write_keeps_stale_report_bytes() {
    let mut harness = Harness::new("report-stale-kept");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness.write_source("reports/out.sarif", "stale\n");
    let reports = harness.workspace.join("reports");
    let mut permissions = fs::metadata(&reports).expect("metadata").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&reports, permissions).expect("readonly");
    let (code, _, err) =
        harness.run(&["lint", "--output=text", "--report=sarif=reports/out.sarif"]);
    dx_tool_sys::fs::make_writable(&reports);
    let report = fs::read_to_string(harness.workspace.join("reports/out.sarif")).expect("report");
    if dx_test_scratch::running_as_root() {
        assert_eq!(code, 0i32, "{err}");
        assert_ne!(report, "stale\n");
        return;
    }
    assert_eq!(code, 1i32, "{err}");
    let message = format!(
        "failed to write sarif report to {}: Permission denied (os error 13)",
        harness.workspace.join("reports/out.sarif").display()
    );
    assert_eq!(
        (stderr_diagnostics(&err), next_steps(&err)),
        (
            vec![("report_failed", message.as_str())],
            vec!["make the report destination writable and run the command again."]
        ),
        "{err}"
    );
    assert_eq!(report, "stale\n");
}
