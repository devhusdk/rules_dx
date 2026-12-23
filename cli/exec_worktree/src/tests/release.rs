use dx_error::notice::NoticeCode;
use std::fs;
use std::path::{Path, PathBuf};

use dx_worktree::ops::{Released, Warning};

use super::support::parsed;
use crate::release::{release_output, release_pool, release_target, slot_number, slot_target};

#[test]
fn release_target_joins_a_relative_path_onto_the_run_dir() {
    let target = release_target(
        Some("../slots/4"),
        Path::new("/ws"),
        Path::new("/home/u/proj"),
    );
    assert_eq!(target, PathBuf::from("/home/u/proj/../slots/4"));
}

#[test]
fn a_digit_only_release_path_names_a_slot() {
    assert_eq!(slot_number("28", Path::new("/nonexistent/dx/28")), Some(28));
    assert_eq!(slot_number("x28", Path::new("/nonexistent/dx/x28")), None);
    assert_eq!(slot_number("", Path::new("/nonexistent")), None);
}

#[test]
fn release_28_drives_to_the_slot_path() {
    let slot_path = |slot: u32| PathBuf::from(format!("/cache/slots/{slot}"));
    let target = slot_target(Some("28"), PathBuf::from("/nonexistent/cwd/28"), slot_path);
    assert_eq!(target, PathBuf::from("/cache/slots/28"));
    let kept = slot_target(
        Some("x28"),
        PathBuf::from("/nonexistent/cwd/x28"),
        slot_path,
    );
    assert_eq!(kept, PathBuf::from("/nonexistent/cwd/x28"));
    let none = slot_target(None, PathBuf::from("/ws"), slot_path);
    assert_eq!(none, PathBuf::from("/ws"));
}

#[test]
fn a_digit_only_release_path_that_exists_stays_a_path() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    assert_eq!(slot_number("28", dir.path()), None);
}

#[test]
fn release_target_keeps_an_absolute_path() {
    let target = release_target(
        Some("/cache/slots/4"),
        Path::new("/ws"),
        Path::new("/home/u/proj"),
    );
    assert_eq!(target, PathBuf::from("/cache/slots/4"));
}

#[test]
fn release_target_defaults_to_the_workspace() {
    let target = release_target(None, Path::new("/ws"), Path::new("/home/u/proj"));
    assert_eq!(target, PathBuf::from("/ws"));
}

#[test]
fn release_target_reads_relative_paths_from_the_bazel_run_directory() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    let run_dir = dx_process::bazel_run_dir(Some(dir.path().as_os_str()), Path::new("/runfiles"));
    let target = release_target(Some("slots/4"), Path::new("/ws"), &run_dir);
    let base = dir.path().canonicalize().expect("canonical");
    assert_eq!(target, base.join("slots/4"));
    assert!(!target.starts_with("/runfiles"), "{}", target.display());
}

pub(super) fn render_release(words: &[&str]) -> String {
    let invocation = parsed(words);
    let released = Released::new(
        false,
        Some("x".to_owned()),
        PathBuf::from("/cache/slots/4"),
        false,
        Some(4),
        vec![Warning::new(
            NoticeCode::DiskLow,
            "low disk: 5.0 GiB free; removed the output bases of free slot(s) 2; 30.0 GiB free now"
                .to_owned(),
        )],
    );
    let mut out = Vec::new();
    release_output(&mut out, &invocation, &released).expect("output");
    String::from_utf8(out).expect("utf8")
}

#[test]
fn release_pool_of_a_gone_workspace_comes_from_the_marker() {
    dx_test_git::pin_git();
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    let root = fs::canonicalize(dir.path()).expect("canonical");
    let main = root.join("repo");
    fs::create_dir_all(&main).expect("main");
    fs::create_dir_all(root.join("pool/.dx")).expect("dx");
    fs::write(
        root.join("pool/.dx/repo"),
        main.to_string_lossy().as_bytes(),
    )
    .expect("marker");
    let gone = root.join("pool/3");
    let pool = release_pool(&gone, &gone).expect("pool from marker");
    assert_eq!(pool.slot_of(&gone), Some(3));
    fs::remove_file(root.join("pool/.dx/repo")).expect("remove marker");
    let _error = release_pool(&gone, &gone).expect_err("the marker is gone");
}

#[test]
fn release_json_emits_the_disk_low_notice_before_the_release_event() {
    let text = render_release(&["worktree", "release", "--output=json"]);
    let events: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .collect();
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event["event"].as_str().expect("event"))
        .collect();
    assert_eq!(kinds, ["command_started", "notice", "slot"], "{text}");
    assert_eq!(events[1]["severity"], "warning");
    assert_eq!(events[1]["code"], "disk_low");
    assert_eq!(events[2]["action"], "release");
    assert_eq!(events[2]["state"], "free");
}

#[test]
fn release_text_prints_the_disk_low_line_before_the_release_line() {
    let text = render_release(&["worktree", "release"]);
    assert_eq!(
        text,
        "dx worktree: low disk: 5.0 GiB free; removed the output bases of free slot(s) 2; 30.0 GiB free now\n\
         dx worktree: released slot 4 at /cache/slots/4\n"
    );
}
