use super::git::local_override_changes;
use crate::resolve::{FakeQuery, NeverQuery};
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::path::Path;

#[test]
fn override_changes_need_no_git_without_outside_overrides() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-none-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"x\", path = \"third_party/x\")\n",
    )
    .unwrap();
    let changes =
        local_override_changes(Path::new("/hermetic/git"), &workspace, &NeverQuery, "base")
            .expect("no overrides");
    assert_eq!(changes, Vec::<String>::new());
}

#[test]
fn override_changes_list_files_under_outside_overrides() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"lib\", path = \"../lib\")\nlocal_path_override(module_name = \"far\", path = \"../../far\")\n",
    ).unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"sub/\n".to_vec()),
        FakeQuery::raw(b"lib/x.rs\0".to_vec()),
        FakeQuery::raw(b"lib/new.rs\0".to_vec()),
    ]);
    let changes =
        local_override_changes(Path::new("/hermetic/git"), &workspace, &query, "base-sha")
            .expect("override changes");
    assert_eq!(changes, strings(&["../lib/new.rs", "../lib/x.rs"]));
    let calls = query.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(
        calls[0].0.contains(&"--show-prefix".to_owned()),
        "{calls:?}"
    );
    assert!(calls[1].0.contains(&"base-sha".to_owned()), "{calls:?}");
    assert!(calls[1].0.ends_with(&[":(top)lib".to_owned()]), "{calls:?}");
    assert!(calls[2].0.contains(&"--full-name".to_owned()), "{calls:?}");
}

#[test]
fn override_changes_keep_a_newline_inside_a_file_name() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-newline-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"lib\", path = \"../lib\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"sub/\n".to_vec()),
        FakeQuery::raw(b"lib/a\nb.rs\0".to_vec()),
        FakeQuery::raw(Vec::new()),
    ]);
    let changes =
        local_override_changes(Path::new("/hermetic/git"), &workspace, &query, "base-sha")
            .expect("override changes");
    assert_eq!(changes, strings(&["../lib/a\nb.rs"]));
}

#[test]
fn override_changes_read_backslash_override_paths_like_slash_paths() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-backslash-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"lib\", path = \"..\\\\lib\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"sub/\n".to_vec()),
        FakeQuery::raw(b"lib/x.rs\0".to_vec()),
        FakeQuery::raw(b"lib/new.rs\0".to_vec()),
    ]);
    let changes =
        local_override_changes(Path::new("/hermetic/git"), &workspace, &query, "base-sha")
            .expect("override changes");
    assert_eq!(changes, strings(&["../lib/new.rs", "../lib/x.rs"]));
    let calls = query.calls();
    assert!(calls[1].0.ends_with(&[":(top)lib".to_owned()]), "{calls:?}");
}

#[test]
fn override_changes_skip_the_override_modules_dx_state() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-dx-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"lib\", path = \"../lib\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"sub/\n".to_vec()),
        FakeQuery::raw(b"lib/x.rs\0".to_vec()),
        FakeQuery::raw(b"lib/.dx/local/leases/process-groups/1-7.lock\0lib/a/.dx/y\0".to_vec()),
    ]);
    let changes = local_override_changes(Path::new("/hermetic/git"), &workspace, &query, "b")
        .expect("override changes");
    assert_eq!(changes, strings(&["../lib/a/.dx/y", "../lib/x.rs"]));
}

#[test]
fn override_changes_skip_the_workspace_dx_state_under_an_ancestor_override() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-anc-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"up\", path = \"../../a\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"a/b/\n".to_vec()),
        FakeQuery::raw(b"a/x.rs\0".to_vec()),
        FakeQuery::raw(b"a/b/.dx/local/leases/process-groups/1-7.lock\0".to_vec()),
    ]);
    let changes = local_override_changes(Path::new("/hermetic/git"), &workspace, &query, "b")
        .expect("override changes");
    assert_eq!(changes, strings(&["../../a/x.rs"]));
}

#[test]
fn override_changes_skip_overrides_outside_the_repository() {
    let scratch = dx_test_scratch::scratch("dx-changed-override-outside-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(
        &workspace,
        "MODULE.bazel",
        "local_path_override(module_name = \"lib\", path = \"../lib\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![FakeQuery::raw(b"\n".to_vec())]);
    let changes = local_override_changes(Path::new("/hermetic/git"), &workspace, &query, "base")
        .expect("outside repo");
    assert_eq!(changes, Vec::<String>::new());
    assert_eq!(query.calls().len(), 1);
}
