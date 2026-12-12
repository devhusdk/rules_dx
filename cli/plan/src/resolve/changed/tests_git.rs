use super::git::{merge_base, missing_base_shallow_error, shallow_clone};
use crate::resolve::{FakeQuery, QueryResult};
use std::path::Path;

#[test]
fn merge_base_returns_the_trimmed_sha() {
    let scratch = dx_test_scratch::tempdir("dx-changed-merge-base-");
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
        let scratch = dx_test_scratch::tempdir("dx-changed-merge-base-bad-");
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
fn a_shallow_marker_makes_a_shallow_clone() {
    use std::fs;
    let scratch = dx_test_scratch::tempdir("dx-changed-shallow-");
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join(".git")).expect("git dir");
    assert!(!shallow_clone(&workspace));
    fs::write(workspace.join(".git/shallow"), "abc\n").expect("shallow");
    assert!(shallow_clone(&workspace));
    assert!(missing_base_shallow_error().contains("fetch-depth: 0"));
}

#[test]
fn worktree_shallow_marker_is_found_through_the_gitdir_pointer() {
    use std::fs;
    let scratch = dx_test_scratch::tempdir("dx-changed-shallow-wt-");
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
    assert!(shallow_clone(&workspace));
}

pub(super) fn git_failure_message(code: Option<i32>, stderr: &str) -> String {
    let scratch = dx_test_scratch::tempdir("dx-changed-git-exit-");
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
