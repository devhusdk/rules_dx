use super::git::{collect_range, collect_working_tree, diff_name_status, merge_base};
use crate::resolve::{FakeQuery, QueryResult};
use dx_testing::cli::strings;
use std::path::Path;

#[test]
fn working_tree_collects_staged_unstaged_and_untracked() {
    let scratch = dx_test_scratch::scratch("dx-changed-worktree-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"M\0pkg/a.py\0".to_vec()),
        FakeQuery::raw(b"M\0pkg/b.py\0".to_vec()),
        FakeQuery::raw(b"pkg/c.py\0".to_vec()),
    ]);
    let changes =
        collect_working_tree(Path::new("/hermetic/git"), &workspace, &query).expect("collect");
    let mut paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, vec!["pkg/a.py", "pkg/b.py", "pkg/c.py"]);
    let untracked = changes
        .iter()
        .find(|change| change.path == "pkg/c.py")
        .expect("untracked");
    assert_eq!(untracked.kind, dx_adopt::ChangeKind::Added);
    let calls = query.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls[0].0.contains(&"--cached".to_owned()), "{calls:?}");
    assert!(!calls[1].0.contains(&"--cached".to_owned()), "{calls:?}");
    assert!(calls[2].0.contains(&"ls-files".to_owned()), "{calls:?}");
    assert!(
        calls[..2].iter().all(|entry| {
            let argv = &entry.0;
            argv.contains(&"--relative".to_owned())
        }),
        "{calls:?}"
    );
    assert!(
        calls.iter().all(|entry| {
            let argv = &entry.0;
            argv.contains(&"-z".to_owned())
        }),
        "{calls:?}"
    );
}

#[test]
fn working_tree_dedupes_across_inputs() {
    let scratch = dx_test_scratch::scratch("dx-changed-worktree-dedupe-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"M\0pkg/a.py\0".to_vec()),
        FakeQuery::raw(b"M\0pkg/a.py\0".to_vec()),
        FakeQuery::raw(b"pkg/a.py\0".to_vec()),
    ]);
    let changes =
        collect_working_tree(Path::new("/hermetic/git"), &workspace, &query).expect("collect");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, "pkg/a.py");
}

#[test]
fn untracked_dx_config_is_a_change() {
    let scratch = dx_test_scratch::scratch("dx-changed-untracked-config-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(Vec::new()),
        FakeQuery::raw(Vec::new()),
        FakeQuery::raw(b".dx/config/ruff/base.toml\0.dx/local/current\0".to_vec()),
    ]);
    let changes =
        collect_working_tree(Path::new("/hermetic/git"), &workspace, &query).expect("collect");
    let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(paths, vec![".dx/config/ruff/base.toml"]);
}

#[test]
fn untracked_dx_state_is_not_a_change() {
    let scratch = dx_test_scratch::scratch("dx-changed-untracked-state-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(Vec::new()),
        FakeQuery::raw(Vec::new()),
        FakeQuery::raw(b".dx/local/leases/process-groups/1-7.lock\0pkg/c.py\0".to_vec()),
    ]);
    let changes =
        collect_working_tree(Path::new("/hermetic/git"), &workspace, &query).expect("collect");
    let paths: Vec<&str> = changes.iter().map(|change| change.path.as_str()).collect();
    assert_eq!(paths, vec!["pkg/c.py"]);
}

#[test]
fn untracked_names_must_be_utf8() {
    let scratch = dx_test_scratch::scratch("dx-changed-untracked-utf8-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![
        FakeQuery::raw(b"M\0pkg/a.py\0".to_vec()),
        FakeQuery::raw(b"M\0pkg/a.py\0".to_vec()),
        FakeQuery::raw(vec![0xff, 0x00]),
    ]);
    let err =
        collect_working_tree(Path::new("/hermetic/git"), &workspace, &query).expect_err("utf8");
    assert!(err.message().contains("UTF-8"), "{err}");
}

#[test]
fn range_diffs_base_against_head() {
    let scratch = dx_test_scratch::scratch("dx-changed-range-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![FakeQuery::raw(b"M\0pkg/a.py\0".to_vec())]);
    let changes = collect_range(
        Path::new("/hermetic/git"),
        &workspace,
        &query,
        "base-sha",
        "head-sha",
    )
    .expect("range");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, "pkg/a.py");
    let calls = query.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(&"base-sha".to_owned()), "{calls:?}");
    assert!(calls[0].0.contains(&"head-sha".to_owned()), "{calls:?}");
    assert!(calls[0].0.contains(&"--relative".to_owned()), "{calls:?}");
    assert!(calls[0].0.contains(&"-z".to_owned()), "{calls:?}");
}

#[test]
fn merge_base_returns_the_trimmed_sha() {
    let scratch = dx_test_scratch::scratch("dx-changed-merge-base-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![FakeQuery::raw(b"  abc123\n".to_vec())]);
    let base = merge_base(
        Path::new("/hermetic/git"),
        &workspace,
        &query,
        "main",
        "HEAD",
    )
    .expect("base");
    assert_eq!(base, "abc123");
    let calls = query.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(&"merge-base".to_owned()), "{calls:?}");
}

#[test]
fn merge_base_rejects_empty_and_ambiguous_output() {
    for (name, stdout) in [("empty", b"".to_vec()), ("two", b"a\nb\n".to_vec())] {
        let scratch = dx_test_scratch::scratch("dx-changed-merge-base-bad-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::raw(stdout)]);
        let err = merge_base(
            Path::new("/hermetic/git"),
            &workspace,
            &query,
            "main",
            "HEAD",
        )
        .expect_err("bad base");
        assert!(err.message().contains("merge-base"), "{name}: {err}");
    }
}

#[test]
fn shallow_clone_turns_diff_failure_into_actionable_error() {
    use std::fs;
    let scratch = dx_test_scratch::scratch("dx-changed-shallow-").unwrap();
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join(".git")).expect("git dir");
    fs::write(workspace.join(".git/shallow"), "abc\n").expect("shallow");
    let query = FakeQuery::new(vec![FakeQuery::failed("fatal: no such commit")]);
    let err = diff_name_status(
        Path::new("/hermetic/git"),
        &workspace,
        &query,
        &strings(&["diff", "--name-status", "-z", "base", "head"]),
    )
    .expect_err("shallow");
    assert!(err.message().contains("shallow"), "{err}");
    assert!(err.message().contains("fetch --unshallow"), "{err}");
    assert_eq!(query.calls().len(), 1, "shallow needs no extra process");
}

#[test]
fn worktree_shallow_marker_is_found_through_the_gitdir_pointer() {
    use std::fs;
    let scratch = dx_test_scratch::scratch("dx-changed-shallow-wt-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let common = scratch.path().join("common.git");
    let gitdir = common.join("worktrees/wt");
    fs::create_dir_all(&gitdir).expect("gitdir");
    fs::write(
        workspace.join(".git"),
        format!("gitdir: {}\n", gitdir.to_string_lossy()),
    )
    .expect("pointer");
    fs::write(common.join("worktrees/wt/commondir"), "../..\n").expect("commondir");
    fs::write(common.join("shallow"), "abc\n").expect("shallow");
    let query = FakeQuery::new(vec![FakeQuery::failed("fatal: no such commit")]);
    let err = diff_name_status(
        Path::new("/hermetic/git"),
        &workspace,
        &query,
        &strings(&["diff", "--name-status", "-z", "base", "head"]),
    )
    .expect_err("shallow worktree");
    assert!(err.message().contains("shallow"), "{err}");
}

#[test]
fn non_shallow_diff_failure_stays_plain() {
    let scratch = dx_test_scratch::scratch("dx-changed-diff-fail-").unwrap();
    let workspace = scratch.path().to_path_buf();
    let query = FakeQuery::new(vec![FakeQuery::failed("fatal: bad revision")]);
    let err = diff_name_status(
        Path::new("/hermetic/git"),
        &workspace,
        &query,
        &strings(&["diff", "--name-status", "-z", "base", "head"]),
    )
    .expect_err("plain failure");
    assert!(err.message().contains("git diff failed"), "{err}");
    assert!(err.message().contains("bad revision"), "{err}");
}

pub(super) fn git_failure_message(code: Option<i32>, stderr: &str) -> String {
    let scratch = dx_test_scratch::scratch("dx-changed-git-exit-").unwrap();
    let query = FakeQuery::new(vec![QueryResult {
        code,
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }]);
    merge_base(
        Path::new("/hermetic/git"),
        scratch.path(),
        &query,
        "origin/main",
        "HEAD",
    )
    .expect_err("git failed")
    .message()
    .to_owned()
}

#[test]
fn a_git_failure_names_the_fatal_line_not_a_leading_warning() {
    let message = git_failure_message(
        Some(128i32),
        "warning: LF will be replaced by CRLF in a.txt.\r\nfatal: bad revision 'x'\r\n",
    );
    assert_eq!(
        message,
        "git merge-base failed: fatal: bad revision 'x' (exit 128)"
    );
}

#[test]
fn a_git_failure_without_output_keeps_its_exit_status() {
    assert_eq!(
        git_failure_message(Some(128i32), ""),
        "git merge-base failed: no Git diagnostic (exit 128)"
    );
    assert_eq!(
        git_failure_message(None, ""),
        "git merge-base failed: no Git diagnostic (ended by a signal)"
    );
}
