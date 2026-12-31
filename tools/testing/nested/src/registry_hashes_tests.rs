use crate::registry_hashes::{STORE, add, learn, stored, try_learn};
use core::time::Duration;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

const A: &str = "https://bcr.bazel.build/modules/a/1/MODULE.bazel";
const B: &str = "https://bcr.bazel.build/modules/b/1/source.json";
const C: &str = "https://bcr.bazel.build/modules/c/1/MODULE.bazel";
const NOT_FOUND: &str = "not found";

fn sha(digit: &str) -> String {
    digit.repeat(64)
}

fn write(dir: &Path, name: &str, value: &Value) {
    fs::write(dir.join(name), value.to_string()).expect("write");
}

fn read(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&fs::read(dir.join(name)).expect("read")).expect("json")
}

fn write_lock(workspace: &Path, hashes: &Value) {
    write(
        workspace,
        "MODULE.bazel.lock",
        &json!({"registryFileHashes": hashes, "facts": {"x": 1i32}}),
    );
}

#[test]
fn learned_hashes_join_the_stored_ones_and_a_new_hash_replaces_an_old_one() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    let workspace = dx_test_scratch::tempdir("nested-hashes-ws-");
    write_lock(workspace.path(), &json!({A: sha("a")}));
    learn(Some(root.path()), workspace.path());
    assert_eq!(read(root.path(), STORE), json!({A: sha("a")}));
    write_lock(workspace.path(), &json!({B: sha("b")}));
    learn(Some(root.path()), workspace.path());
    assert_eq!(read(root.path(), STORE), json!({A: sha("a"), B: sha("b")}));
    write_lock(workspace.path(), &json!({A: sha("c")}));
    learn(Some(root.path()), workspace.path());
    assert_eq!(read(root.path(), STORE), json!({A: sha("c"), B: sha("b")}));
}

#[test]
fn absent_files_and_other_registries_are_not_learned() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    let workspace = dx_test_scratch::tempdir("nested-hashes-ws-");
    learn(Some(root.path()), workspace.path());
    assert!(!root.path().join(STORE).exists());
    write_lock(
        workspace.path(),
        &json!({A: NOT_FOUND, B: sha("b"), "https://bcr.example/modules/c/1/MODULE.bazel": sha("c")}),
    );
    learn(Some(root.path()), workspace.path());
    assert_eq!(read(root.path(), STORE), json!({B: sha("b")}));
}

#[test]
fn stored_hashes_fill_the_gaps_of_a_lock_and_change_nothing_else() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    let workspace = dx_test_scratch::tempdir("nested-hashes-ws-");
    write(
        root.path(),
        STORE,
        &json!({A: sha("d"), B: sha("d"), C: sha("d")}),
    );
    write_lock(workspace.path(), &json!({A: sha("a"), C: NOT_FOUND}));
    add(Some(root.path()), workspace.path());
    assert_eq!(
        read(workspace.path(), "MODULE.bazel.lock"),
        json!({
            "registryFileHashes": {A: sha("a"), B: sha("d"), C: NOT_FOUND},
            "facts": {"x": 1i32},
        })
    );
}

#[test]
fn only_checksums_are_seeded_and_a_malformed_lock_is_an_error() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    let workspace = dx_test_scratch::tempdir("nested-hashes-ws-");
    for invalid in [NOT_FOUND, "", "abc", &sha("g"), &sha("A"), &"a".repeat(65)] {
        write(root.path(), STORE, &json!({A: invalid, B: sha("b")}));
        write_lock(workspace.path(), &json!({}));
        add(Some(root.path()), workspace.path());
        assert_eq!(
            read(workspace.path(), "MODULE.bazel.lock")["registryFileHashes"],
            json!({B: sha("b")}),
            "{invalid:?}"
        );
        write_lock(workspace.path(), &json!({A: invalid}));
        let learned = try_learn(root.path(), workspace.path());
        assert_eq!(learned.is_ok(), invalid == NOT_FOUND, "{learned:?}");
    }
    write(root.path(), STORE, &json!({B: sha("b")}));
    for (lock, reason) in [
        (json!({}), "is not an object"),
        (json!({"registryFileHashes": []}), "is not an object"),
        (
            json!({"registryFileHashes": {A: null, B: sha("c")}}),
            "malformed hash null",
        ),
    ] {
        write(workspace.path(), "MODULE.bazel.lock", &lock);
        let error = try_learn(root.path(), workspace.path()).expect_err("malformed");
        assert!(error.contains(reason), "{error}");
        assert_eq!(read(root.path(), STORE), json!({B: sha("b")}));
    }
}

#[test]
fn an_absent_store_is_empty_and_an_unreadable_one_is_an_error() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    assert!(stored(root.path()).expect("absent").is_empty());
    fs::create_dir_all(root.path().join(STORE)).expect("mkdir");
    let error = stored(root.path()).expect_err("unreadable");
    assert!(error.contains(STORE), "{error}");
}

#[test]
fn a_broken_store_changes_nothing_until_it_is_deleted() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    let workspace = dx_test_scratch::tempdir("nested-hashes-ws-");
    let store = root.path().join(STORE);
    fs::write(&store, "{\"").expect("write");
    write_lock(workspace.path(), &json!({A: sha("a")}));
    let lock = read(workspace.path(), "MODULE.bazel.lock");
    let error = stored(root.path()).expect_err("broken");
    assert!(error.contains(&store.display().to_string()), "{error}");
    add(Some(root.path()), workspace.path());
    assert_eq!(read(workspace.path(), "MODULE.bazel.lock"), lock);
    learn(Some(root.path()), workspace.path());
    assert_eq!(fs::read(&store).expect("read"), b"{\"");
    fs::remove_file(&store).expect("delete");
    learn(Some(root.path()), workspace.path());
    assert_eq!(read(root.path(), STORE), json!({A: sha("a")}));
}

#[test]
fn a_store_that_already_holds_every_hash_is_not_written() {
    let root = dx_test_scratch::tempdir("nested-hashes-root-");
    let workspace = dx_test_scratch::tempdir("nested-hashes-ws-");
    write_lock(workspace.path(), &json!({A: sha("a")}));
    learn(Some(root.path()), workspace.path());
    let store = root.path().join(STORE);
    let written = SystemTime::UNIX_EPOCH + Duration::from_hours(1);
    dx_test_scratch::set_modified(&store, written).expect("mtime");
    learn(Some(root.path()), workspace.path());
    let modified = fs::metadata(&store).and_then(|meta| meta.modified());
    assert_eq!(modified.expect("mtime"), written);
}
