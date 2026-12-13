use super::affected::resolve_affected;
use super::tests_support::{change, graph};
use super::types::WidenedScope;
use crate::resolve::ResolveError;
use crate::resolve::{FakeQuery, QueryFailure};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;

#[test]
fn readme_outside_every_rule_selects_nothing() {
    let scratch = dx_test_scratch::tempdir("dx-changed-unrelated-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "BUILD.bazel", "").unwrap();
    write(&workspace, "README.md", "x\n").unwrap();
    write(&workspace, "pkg/README.md", "x\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[
        ("//:root", &["//:root.txt"]),
        ("//pkg:lib", &["//pkg:lib.py"]),
    ])]);
    let selection = resolve_affected(
        &[
            change("README.md", dx_adopt::ChangeKind::Modified),
            change("pkg/README.md", dx_adopt::ChangeKind::Added),
        ],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("unowned");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn added_file_a_glob_matches_selects_its_owner() {
    let scratch = dx_test_scratch::tempdir("dx-changed-glob-added-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/new.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[
        ("//pkg:lib", &["//pkg:old.py", "//pkg:new.py"]),
        ("//pkg:other", &["//pkg:other.py"]),
    ])]);
    let selection = resolve_affected(
        &[change("pkg/new.py", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("owned");
    assert_eq!(selection.targets, strings(&["//pkg:lib"]));
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn spaced_names_resolve_verbatim() {
    let scratch = dx_test_scratch::tempdir("dx-changed-spaced-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/space name.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &["//pkg:space name.py"])])]);
    let selection = resolve_affected(
        &[change("pkg/space name.py", dx_adopt::ChangeKind::Added)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("spaced resolves");
    assert_eq!(selection.targets, strings(&["//pkg:lib"]));
    assert_eq!(query.calls().len(), 1);
}

#[test]
fn ownership_failures_stay_query_failed() {
    let scratch = dx_test_scratch::tempdir("dx-changed-owner-fail-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![FakeQuery::failed("ERROR: no such package\nmore\n")]);
    let err = resolve_affected(
        &[change("pkg/a.py", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect_err("failed");
    assert_eq!(
        err,
        ResolveError::QueryFailed {
            label: "kind('rule', deps(//...))".to_owned(),
            failure: QueryFailure::exit_for_test(2, "ERROR: no such package\nmore"),
        }
    );
}

#[test]
fn partially_owned_batches_select_only_the_owners() {
    let scratch = dx_test_scratch::tempdir("dx-changed-partial-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "pkg/owned.py", "x = 1\n").unwrap();
    write(&workspace, "pkg/orphan.py", "x = 1\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//pkg:lib", &["//pkg:owned.py"])])]);
    let selection = resolve_affected(
        &[
            change("pkg/owned.py", dx_adopt::ChangeKind::Modified),
            change("pkg/orphan.py", dx_adopt::ChangeKind::Modified),
        ],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("partial resolves");
    assert_eq!(selection.targets, strings(&["//pkg:lib"]));
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}
