use super::affected::resolve_affected;
use super::tests_support::{change, graph};
use super::types::WidenedScope;
use crate::resolve::ResolveError;
use crate::resolve::{FakeQuery, NeverQuery, resolve};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;

#[test]
fn affected_matches_plain_resolve_for_attributed_files() {
    let workspace_files = ["pkg/a.py", "pkg/b.py"];
    let rules: [(&str, &[&str]); 2] = [
        ("//pkg:lib", &["//pkg:a.py", "//pkg:b.py"]),
        ("//pkg:extra", &["//pkg:a.py", "//pkg:b.py"]),
    ];
    let mut affected_targets = Vec::new();
    let mut resolved_targets = Vec::new();
    for _ in 0i32..2i32 {
        let scratch = dx_test_scratch::tempdir("dx-changed-parity-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/b.py", "x = 1\n").unwrap();
        let affected_query = FakeQuery::new(vec![graph(&rules)]);
        let affected = resolve_affected(
            &workspace_files
                .iter()
                .map(|path| change(path, dx_adopt::ChangeKind::Modified))
                .collect::<Vec<_>>(),
            &BTreeSet::new(),
            &workspace,
            &affected_query,
            &[],
            &[],
            None,
        )
        .expect("affected");
        assert_eq!(affected.widened, Vec::<WidenedScope>::new());
        assert_eq!(affected_query.calls().len(), 1);
        assert!(affected.graph.is_some());
        affected_targets.push(affected.targets);
        let resolved_query = FakeQuery::new(vec![graph(&rules)]);
        let resolved = resolve(
            &workspace_files
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            &workspace,
            &resolved_query,
            &[],
        )
        .expect("resolve");
        resolved_targets.push(resolved.targets);
    }
    assert_eq!(affected_targets[0], affected_targets[1]);
    assert_eq!(affected_targets, resolved_targets);
}

#[test]
fn resolve_rejects_deleted_paths_that_affected_widens() {
    let scratch = dx_test_scratch::tempdir("dx-changed-deleted-parity-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    let err = resolve(&strings(&["pkg/gone.py"]), &workspace, &NeverQuery, &[])
        .expect_err("deleted path has no worktree file");
    assert_eq!(
        err,
        ResolveError::PathNotFound {
            scope: "pkg/gone.py".to_owned(),
        }
    );
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &[])])]);
    let selection = resolve_affected(
        &[change("pkg/gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("affected widens instead of failing");
    assert_eq!(selection.targets, strings(&["//pkg:all"]));
}

#[test]
fn control_names_fail_before_any_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-control-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/ok.py", "x = 1\n").unwrap();
    let err = resolve_affected(
        &[change("pkg/we\nird.py", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &NeverQuery,
        &[],
        &[],
        None,
    )
    .expect_err("control characters fail");
    assert_eq!(
        err,
        ResolveError::UnsupportedName {
            scope: "pkg/we\nird.py".to_owned(),
        }
    );
}

#[test]
fn escaping_paths_fail_before_any_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-escape-");
    let workspace = scratch.path().to_path_buf();
    for scope in ["../escape.py", "pkg/../../escape.py", "/abs/path.py"] {
        let err = resolve_affected(
            &[change(scope, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            &workspace,
            &NeverQuery,
            &[],
            &[],
            None,
        )
        .expect_err("escape fails");
        assert_eq!(
            err,
            ResolveError::OutsideWorkspace {
                scope: scope.to_owned(),
            },
            "{scope}"
        );
    }
}

#[test]
fn files_without_enclosing_package_select_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-changed-no-package-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "docs/guide.md", "# guide\n").unwrap();
    let selection = resolve_affected(
        &[change("docs/guide.md", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &NeverQuery,
        &[],
        &[],
        None,
    )
    .expect("no package resolves");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn nested_packages_widen_to_the_nearest_pattern() {
    let scratch = dx_test_scratch::tempdir("dx-changed-nested-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "outer/BUILD.bazel", "").unwrap();
    write(&workspace, "outer/inner/BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//outer/inner:lib", &[])])]);
    let selection = resolve_affected(
        &[change("outer/inner/gone.py", dx_adopt::ChangeKind::Deleted)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("nested widens");
    assert_eq!(selection.targets, strings(&["//outer/inner:all"]));
}
