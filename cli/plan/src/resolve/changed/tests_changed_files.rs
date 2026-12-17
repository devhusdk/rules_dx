use super::scope::package_all;
use super::tests_support::{ROOT_BUILD, change, graph, renamed, resolve_affected};
use super::types::{AffectedSelection, WidenedScope};
use crate::resolve::ResolveError;
use crate::resolve::{FakeQuery, QueryFailure};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;

use super::baseline::Baseline;
use dx_tree_digest::digest_table::{StatCache, scan_with};
use std::time::SystemTime;

#[test]
fn package_all_keeps_the_repo_and_drops_the_name() {
    for (label, scope) in [
        ("//p:n", "//p:all"),
        ("//:n", "//:all"),
        ("//a/b", "//a/b:all"),
        ("@r//p:n", "@r//p:all"),
        ("@@r+//p:n", "@@r+//p:all"),
        (":n", "//..."),
        ("p:n", "//..."),
    ] {
        assert_eq!(package_all(label), scope, "{label}");
    }
}

#[test]
fn deleted_unowned_file_widens_to_its_package() {
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &["//pkg:a.py"])])]);
    let selection = resolve_affected(
        &[change("pkg/gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("deleted widens");
    assert_eq!(selection.targets, strings(&["//pkg:all"]));
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].scope, "//pkg:all");
    assert_eq!(selection.widened[0].reason, "deleted pkg/gone.py");
    assert_ne!(selection.widened, Vec::<WidenedScope>::new());
    assert!(selection.graph.is_some());
    assert_eq!(query.calls().len(), 1);
}

#[test]
fn broken_packages_fail_affected_only_when_a_change_is_inside_them() {
    let scratch = dx_test_scratch::tempdir("dx-changed-broken-sibling-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "cli/lcov/BUILD.bazel", "").unwrap();
    write(&workspace, "cli/lcov/src/main.rs", "fn main() {}\n").unwrap();
    write(&workspace, "broken/BUILD.bazel", "nope()\n").unwrap();
    write(&workspace, "broken/data.txt", "x\n").unwrap();
    let build_error = format!(
        "Loading: 0 packages loaded\n\
         ERROR: {}/broken/BUILD.bazel:1:1: name 'nope' is not defined\n\
         WARNING: --keep_going specified, ignoring errors.  Results may be inaccurate\n",
        workspace.display()
    );
    let load_error =
        "ERROR: error loading package 'broken': compilation of module 'defs.bzl' failed\n";
    let unknown_error = "ERROR: Evaluation of query failed\n";
    for (stderr, path, selected) in [
        (
            build_error.as_str(),
            "cli/lcov/src/main.rs",
            Some("//cli/lcov:lcov"),
        ),
        (build_error.as_str(), "broken/data.txt", None),
        (load_error, "cli/lcov/src/main.rs", Some("//cli/lcov:lcov")),
        (load_error, "broken/data.txt", None),
        (unknown_error, "cli/lcov/src/main.rs", None),
    ] {
        let mut partial = graph(&[
            ("//cli/lcov:lcov", &["//cli/lcov:src/main.rs"]),
            ("//broken:data", &["//broken:data.txt"]),
        ]);
        partial.code = Some(3i32);
        partial.stderr = stderr.as_bytes().to_vec();
        let query = FakeQuery::new(vec![partial]);
        let result = resolve_affected(
            &[change(path, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            &workspace,
            &query,
            &[],
            &[],
            None,
        );
        match selected {
            Some(target) => {
                let selection = result.expect("unrelated broken package is dropped");
                assert_eq!(selection.targets, strings(&[target]), "{path} {stderr}");
                assert_eq!(selection.widened, Vec::<WidenedScope>::new());
                let graph = selection.graph.as_ref().expect("graph is loaded");
                assert_eq!(graph.unloaded_packages(), strings(&["//broken"]));
            }
            None => assert!(
                matches!(
                    result,
                    Err(ResolveError::QueryFailed {
                        failure: QueryFailure::Exit {
                            status: Some(3i32),
                            excerpt: Some(_),
                        },
                        ..
                    })
                ),
                "{path} {stderr}: {result:?}"
            ),
        }
    }
}

#[test]
fn deleted_file_still_named_by_a_rule_selects_it() {
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-named-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &["//pkg:gone.py"])])]);
    let selection = resolve_affected(
        &[change("pkg/gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("deleted resolves");
    assert_eq!(selection.targets, strings(&["//pkg:lib"]));
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn deleted_build_file_selects_the_package_that_takes_its_files() {
    use std::fs;
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-build-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "BUILD.bazel", "").unwrap();
    fs::create_dir_all(workspace.join("pkg")).expect("mkdir");
    let selection = resolve_affected(
        &[change("pkg/BUILD.bazel", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &FakeQuery::new(Vec::new()).holding(&["bazel_tools"]),
        &[],
        &[],
        None,
    )
    .expect("deleted build widens");
    assert_eq!(selection.targets, strings(&["//:all"]));
    assert_eq!(selection.widened[0].reason, "deleted pkg/BUILD.bazel");
}

#[test]
fn deleted_file_without_package_selects_nothing() {
    use std::fs;
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-nopkg-");
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join("docs")).expect("mkdir");
    let selection = resolve_affected(
        &[change("docs/gone.md", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &FakeQuery::new(Vec::new()).holding(&["bazel_tools"]),
        &[],
        &[],
        None,
    )
    .expect("deleted resolves");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn deleted_root_file_widens_to_root_package() {
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-root-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//:lib", &[])])]);
    let selection = resolve_affected(
        &[change("gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("deleted widens");
    assert_eq!(selection.targets, strings(&["//:all"]));
}

#[test]
fn rename_keeps_target_and_widens_missing_source_to_its_package() {
    let scratch = dx_test_scratch::tempdir("dx-changed-rename-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &["//pkg:a.py"])])]);
    let selection = resolve_affected(
        &[renamed("pkg/was.py", "pkg/a.py")],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("rename resolves");
    assert_eq!(
        selection.targets,
        strings(&["//pkg:all", "//pkg:lib"]),
        "existing side keeps its owner while the missing source widens"
    );
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].reason, "renamed from pkg/was.py");
    assert_eq!(query.calls().len(), 1, "one batched ownership query");
}

#[test]
fn build_inputs_add_their_package_and_owners() {
    let scratch = dx_test_scratch::tempdir("dx-changed-build-owned-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/space name.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[(
        "//pkg:lib",
        &["//pkg:BUILD.bazel", "//pkg:space name.py"],
    )])]);
    let selection = resolve_affected(
        &[
            change("pkg/space name.py", dx_adopt::ChangeKind::Added),
            change("pkg/BUILD.bazel", dx_adopt::ChangeKind::Modified),
        ],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("attributed");
    assert_eq!(selection.targets, strings(&["//pkg:all", "//pkg:lib"]));
    assert_eq!(
        selection.widened,
        vec![WidenedScope {
            scope: "//pkg:all".to_owned(),
            reason: "build file pkg/BUILD.bazel".to_owned(),
            repos: Vec::new(),
        }]
    );
    assert_ne!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(query.calls().len(), 1, "one graph query");
    assert!(selection.graph.is_some());
}

#[test]
fn build_edit_selects_its_package_and_unowned_files_add_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-changed-build-unowned-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &[])])]);
    let selection = resolve_affected(
        &[
            change("pkg/a.py", dx_adopt::ChangeKind::Modified),
            change("pkg/BUILD.bazel", dx_adopt::ChangeKind::Modified),
        ],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("build edit resolves");
    assert_eq!(selection.targets, strings(&["//pkg:all"]));
    assert_eq!(query.calls().len(), 1, "one graph query");
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].reason, "build file pkg/BUILD.bazel");
}

#[test]
fn build_only_edit_with_sole_corpus_owner_selects_package() {
    let scratch = dx_test_scratch::tempdir("dx-changed-build-corpus-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[
        ("//pkg:corpus_starlark", &["//pkg:BUILD.bazel"]),
        ("//pkg:lib", &["//pkg:a.py"]),
    ])]);
    let selection = resolve_affected(
        &[change("pkg/BUILD.bazel", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("build edit resolves");
    assert_eq!(
        selection.targets,
        strings(&["//pkg:all", "//pkg:corpus_starlark"])
    );
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].scope, "//pkg:all");
    assert_eq!(selection.widened[0].reason, "build file pkg/BUILD.bazel");
    assert_eq!(query.calls().len(), 1, "one graph query");
}

#[test]
fn added_build_file_without_a_base_selects_its_tree_and_parent_package() {
    let scratch = dx_test_scratch::tempdir("dx-changed-build-added-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/new/BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = resolve_affected(
        &[change("pkg/new/BUILD.bazel", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("new package widens");
    assert_eq!(selection.targets, strings(&["//pkg/new/...", "//pkg:all"]));
    assert_eq!(selection.widened.len(), 2);
    assert!(
        selection
            .widened
            .iter()
            .all(|widened| widened.reason == "new package pkg/new/BUILD.bazel")
    );
}

#[test]
fn added_build_file_in_a_directory_new_since_the_base_scopes_to_it_and_its_parent() {
    let cases = [
        (None, "pkg", vec!["//pkg/new/...", "//pkg:all"]),
        (None, "", vec!["//:all", "//pkg/new/..."]),
        (
            Some("pkg/new/old.txt"),
            "pkg",
            vec!["//pkg/new:all", "//pkg:all"],
        ),
        (
            Some("pkg/other.txt"),
            "pkg",
            vec!["//pkg/new/...", "//pkg:all"],
        ),
    ];
    for (based, parent_package, want) in cases {
        let base_dir = dx_test_scratch::tempdir("dx-changed-build-base-");
        write(base_dir.path(), "BUILD.bazel", "").unwrap();
        if let Some(path) = based {
            write(base_dir.path(), path, "").unwrap();
        }
        let base = Baseline {
            table: scan_with(
                base_dir.path(),
                &mut StatCache::default(),
                SystemTime::now(),
            )
            .expect("scan base")
            .0,
            ..Baseline::default()
        };
        let scratch = dx_test_scratch::tempdir("dx-changed-build-new-dir-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "BUILD.bazel", "").unwrap();
        if parent_package == "pkg" {
            write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        }
        write(&workspace, "pkg/new/BUILD.bazel", "").unwrap();
        let query = FakeQuery::new(vec![graph(&[])]);
        let selection = resolve_affected(
            &[change("pkg/new/BUILD.bazel", dx_adopt::ChangeKind::Added)],
            &BTreeSet::new(),
            &workspace,
            &query,
            &[],
            &[],
            Some(&base),
        )
        .expect("new package resolves");
        let scopes: Vec<&str> = selection
            .widened
            .iter()
            .map(|widened| widened.scope.as_str())
            .collect();
        assert_eq!(scopes, want, "{parent_package} {based:?}");
        assert!(
            selection
                .widened
                .iter()
                .all(|widened| widened.reason == "new package pkg/new/BUILD.bazel")
        );
    }
}

#[test]
fn root_build_edit_selects_root_package() {
    let scratch = dx_test_scratch::tempdir("dx-changed-build-root-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "BUILD", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = resolve_affected(
        &[change("BUILD", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("root build edit resolves");
    assert_eq!(selection.targets, strings(&["//:all"]));
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].reason, "build file BUILD");
}

pub(super) fn root_build_edit(prefix: &str, head: &str) -> AffectedSelection {
    let scratch = dx_test_scratch::tempdir(prefix);
    let workspace = scratch.path();
    write(workspace, "BUILD.bazel", head).unwrap();
    let base = Baseline {
        builds: [("BUILD.bazel".to_owned(), ROOT_BUILD.to_owned())].into(),
        ..Baseline::default()
    };
    let query = FakeQuery::new(vec![graph(&[
        ("//:a", &["//:a.txt"]),
        ("//:a_test", &["//:a"]),
        ("//:b", &["//:b.txt"]),
        ("//:b_test", &["//:b"]),
        ("//:corpus_starlark", &["//:BUILD.bazel"]),
        ("//pkg:uses_a", &["//:a"]),
    ])]);
    resolve_affected(
        &[change("BUILD.bazel", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        &query,
        &[],
        &[],
        Some(&base),
    )
    .expect("root build edit resolves")
}

#[test]
fn root_build_target_edit_selects_that_target_and_its_users() {
    let head = ROOT_BUILD.replace("\"a.txt\"", "\"a.txt\", \"a2.txt\"");
    let selection = root_build_edit("dx-changed-build-target-", &head);
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(selection.targets, strings(&["//:a", "//:corpus_starlark"]));
    let graph = selection.graph.as_ref().expect("graph");
    assert_eq!(
        graph.affected(&selection.targets),
        strings(&["//:a", "//:a_test", "//:corpus_starlark", "//pkg:uses_a"])
    );
}

#[test]
fn root_build_added_target_selects_the_package() {
    let head = format!("{ROOT_BUILD}\nfilegroup(name = \"new_test\")\n");
    let selection = root_build_edit("dx-changed-build-added-", &head);
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].reason, "build file BUILD.bazel");
    assert_eq!(
        selection.targets,
        strings(&["//:all", "//:corpus_starlark"])
    );
}

#[test]
fn root_build_macro_binding_selects_the_package() {
    let head = format!("{ROOT_BUILD}\nX = my_macro(name = \"foo\")\n");
    let selection = root_build_edit("dx-changed-build-macro-", &head);
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].reason, "build file BUILD.bazel");
}

#[test]
fn root_build_comment_edit_selects_only_build_file_owners() {
    let head = format!("# note\n{ROOT_BUILD}");
    let selection = root_build_edit("dx-changed-build-comment-", &head);
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(selection.targets, strings(&["//:corpus_starlark"]));
}

#[test]
fn root_build_package_edit_still_selects_the_package() {
    let head = ROOT_BUILD.replace("//visibility:public", "//pkg:__pkg__");
    let selection = root_build_edit("dx-changed-build-package-", &head);
    assert_eq!(
        selection.targets,
        strings(&["//:all", "//:corpus_starlark"])
    );
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].reason, "build file BUILD.bazel");
}

#[test]
fn single_unowned_file_selects_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-changed-single-unowned-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &[])])]);
    let selection = resolve_affected(
        &[change("pkg/a.py", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("single unowned resolves");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(query.calls().len(), 1);
}
