use super::apply_collected_changes;
use dx_digest::blake3 as digest;
use dx_exec_core::common::{
    FileChange, REASON_BREAKS_BUILD, REASON_INCOMPLETE_COLLECTION, REASON_INVALID_EDITS,
    REASON_STALE_SOURCE, REASON_WRITE_FAILED,
};
use dx_exec_quality_testing::failing_writes;
use std::fs;
use std::sync::{Arc, Mutex};

fn write_workspace(name: &str, files: &[(&str, &[u8])]) -> dx_test_scratch::TempDir {
    let workspace = dx_test_scratch::tempdir(&format!("dx-exec-quality-test-{name}-"));
    for (path, bytes) in files {
        let full = workspace.path().join(path);
        fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        fs::write(&full, bytes).expect("write source");
    }
    workspace
}

fn full_replace(path: &str, original: &[u8], terminal: &str) -> FileChange {
    FileChange {
        path: path.to_owned(),
        original_digest: digest(original),
        edits: vec![(0, original.len() as u64, terminal.to_owned())],
    }
}

#[test]
fn check_mode_writes_nothing() {
    let workspace = write_workspace("apply-check", &[("src/a.rs", b"BAD\n")]);
    let change = full_replace("src/a.rs", b"BAD\n", "GOOD\n");
    let outcome = apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        workspace.path(),
        false,
        true,
        &[change],
    );
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"BAD\n"
    );
    assert!(outcome.applied.is_empty());
    assert!(outcome.not_applied.is_empty(), "{:?}", outcome.not_applied);
}

#[test]
fn incomplete_collection_writes_nothing() {
    let workspace = write_workspace("apply-incomplete", &[("src/a.rs", b"BAD\n")]);
    let change = full_replace("src/a.rs", b"BAD\n", "GOOD\n");
    let outcome = apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        workspace.path(),
        true,
        false,
        &[change],
    );
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"BAD\n"
    );
    assert_eq!(outcome.applied.get("src/a.rs"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![("src/a.rs".to_owned(), REASON_INCOMPLETE_COLLECTION)]
    );
}

#[test]
fn stale_source_untouched_while_valid_file_applies() {
    let workspace = write_workspace(
        "apply-mixed",
        &[("src/a.rs", b"BAD\n"), ("src/b.rs", b"STALE\n")],
    );
    let valid = full_replace("src/a.rs", b"BAD\n", "GOOD\n");
    let stale = FileChange {
        path: "src/b.rs".to_owned(),
        original_digest: digest(b"OTHER\n"),
        edits: vec![(0, 6, "NEW\n".to_owned())],
    };
    let outcome = apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        workspace.path(),
        true,
        true,
        &[valid, stale],
    );
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"GOOD\n"
    );
    assert_eq!(
        fs::read(workspace.path().join("src/b.rs")).expect("read back"),
        b"STALE\n"
    );
    assert_eq!(outcome.applied.get("src/a.rs"), Some(&true));
    assert_eq!(outcome.applied.get("src/b.rs"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![("src/b.rs".to_owned(), REASON_STALE_SOURCE)]
    );
}

#[test]
fn a_source_edited_while_an_earlier_file_is_written_keeps_the_edit() {
    let workspace = write_workspace(
        "apply-race",
        &[("src/a.rs", b"BAD\n"), ("src/b.rs", b"ALSO\n")],
    );
    let first = full_replace("src/a.rs", b"BAD\n", "GOOD\n");
    let second = full_replace("src/b.rs", b"ALSO\n", "FINE\n");
    let edited = workspace.path().join("src/b.rs");
    let raced = edited.clone();
    let write = move |path: &std::path::Path, bytes: &[u8]| {
        fs::write(&raced, b"MINE\n")?;
        dx_atomic_fs::write_user_file(path, bytes)
    };
    let outcome = apply_collected_changes(&write, workspace.path(), true, true, &[first, second]);
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"GOOD\n"
    );
    assert_eq!(fs::read(&edited).expect("read back"), b"MINE\n");
    assert_eq!(outcome.applied.get("src/a.rs"), Some(&true));
    assert_eq!(outcome.applied.get("src/b.rs"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![("src/b.rs".to_owned(), REASON_STALE_SOURCE)]
    );
}

#[test]
fn failed_write_leaves_source_untouched() {
    let workspace = write_workspace("apply-write-fails", &[("src/a.rs", b"BAD\n")]);
    let change = full_replace("src/a.rs", b"BAD\n", "GOOD\n");
    let fs = failing_writes(&[workspace.path().join("src/a.rs")]);
    let outcome = apply_collected_changes(&fs, workspace.path(), true, true, &[change]);
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"BAD\n"
    );
    assert_eq!(outcome.applied.get("src/a.rs"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![("src/a.rs".to_owned(), REASON_WRITE_FAILED)]
    );
}

#[test]
fn failed_write_keeps_other_written_files() {
    let workspace = write_workspace(
        "apply-write-partial",
        &[("src/a.rs", b"BAD\n"), ("src/b.rs", b"ALSO\n")],
    );
    let first = full_replace("src/a.rs", b"BAD\n", "GOOD\n");
    let second = full_replace("src/b.rs", b"ALSO\n", "FINE\n");
    let fs = failing_writes(&[workspace.path().join("src/a.rs")]);
    let outcome = apply_collected_changes(&fs, workspace.path(), true, true, &[first, second]);
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"BAD\n"
    );
    assert_eq!(
        fs::read(workspace.path().join("src/b.rs")).expect("read back"),
        b"FINE\n"
    );
    assert_eq!(outcome.applied.get("src/a.rs"), Some(&false));
    assert_eq!(outcome.applied.get("src/b.rs"), Some(&true));
    assert_eq!(
        outcome.not_applied,
        vec![("src/a.rs".to_owned(), REASON_WRITE_FAILED)]
    );
}

#[test]
fn symlinked_source_is_written_through_the_link() {
    let workspace = write_workspace("apply-link", &[("common/shared.py", b"BAD\n")]);
    let link = workspace.path().join("src");
    dx_os_sys_core::fs::link_dir(std::path::Path::new("common"), &link).expect("link");
    let written = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&written);
    let write = move |path: &std::path::Path, bytes: &[u8]| {
        log.lock().expect("lock").push(path.to_path_buf());
        dx_atomic_fs::write_user_file(path, bytes)
    };
    let change = full_replace("src/shared.py", b"BAD\n", "GOOD\n");
    let outcome = apply_collected_changes(&write, workspace.path(), true, true, &[change]);
    assert!(dx_os_sys_core::fs::is_link(&link));
    let target = workspace.path().join("common/shared.py");
    assert_eq!(fs::read(&target).expect("read back"), b"GOOD\n");
    assert_eq!(
        *written.lock().expect("written"),
        [fs::canonicalize(&target).expect("canonical target")],
        "the write names the linked file, not the link"
    );
    assert_eq!(outcome.applied.get("src/shared.py"), Some(&true));
    assert!(outcome.not_applied.is_empty(), "{:?}", outcome.not_applied);
}

#[test]
fn symlink_leaving_workspace_is_not_applied() {
    let outside = write_workspace("apply-link-outside", &[("shared.py", b"BAD\n")]);
    let workspace = write_workspace("apply-link-inside", &[]);
    let link = workspace.path().join("src");
    dx_os_sys_core::fs::link_dir(outside.path(), &link).expect("link");
    let change = full_replace("src/shared.py", b"BAD\n", "GOOD\n");
    let outcome = apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        workspace.path(),
        true,
        true,
        &[change],
    );
    assert!(dx_os_sys_core::fs::is_link(&link));
    assert_eq!(
        fs::read(outside.path().join("shared.py")).expect("read back"),
        b"BAD\n"
    );
    assert_eq!(outcome.applied.get("src/shared.py"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![(
            "src/shared.py".to_owned(),
            dx_exec_core::common::REASON_OUTSIDE_WORKSPACE
        )]
    );
}

#[test]
fn invalid_edits_rejected_without_write() {
    let workspace = write_workspace("apply-invalid", &[("src/a.rs", b"BAD\n")]);
    let change = FileChange {
        path: "src/a.rs".to_owned(),
        original_digest: digest(b"BAD\n"),
        edits: vec![(5, 2, "X".to_owned())],
    };
    let outcome = apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        workspace.path(),
        true,
        true,
        &[change],
    );
    assert_eq!(
        fs::read(workspace.path().join("src/a.rs")).expect("read back"),
        b"BAD\n"
    );
    assert_eq!(outcome.applied.get("src/a.rs"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![("src/a.rs".to_owned(), REASON_INVALID_EDITS)]
    );
}

#[test]
fn put_back_restores_what_dx_wrote_and_leaves_newer_text() {
    let files: [(&str, &[u8]); 2] = [("src/a.rs", b"BAD\n"), ("src/b.rs", b"BAD\n")];
    let workspace = write_workspace("apply-put-back", &files);
    let changes = files.map(|(path, original)| full_replace(path, original, "GOOD\n"));
    let fs = &dx_atomic_fs::write_user_file;
    let mut outcome = apply_collected_changes(fs, workspace.path(), true, true, &changes);
    assert!(outcome.wrote());
    fs::write(workspace.path().join("src/b.rs"), "NEWER\n").expect("edit");
    assert!(!outcome.put_back(fs, workspace.path(), &changes, REASON_BREAKS_BUILD));
    let read = |path: &str| fs::read_to_string(workspace.path().join(path)).expect("read back");
    assert_eq!(read("src/a.rs"), "BAD\n");
    assert_eq!(read("src/b.rs"), "NEWER\n");
    assert_eq!(
        outcome.not_applied,
        [("src/a.rs".to_owned(), REASON_BREAKS_BUILD)]
    );
    assert_eq!(outcome.kept, ["src/b.rs"]);
}
