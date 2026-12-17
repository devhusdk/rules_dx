use super::tests_support::{change, graph, resolve_affected};
use super::types::WidenedScope;
use super::workspace_inputs::rc_import_paths;
use crate::resolve::{FakeQuery, NeverQuery};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;

#[test]
fn workspace_inputs_widen_to_repository_without_query() {
    for changed in [
        "dx.toml",
        ".bazelrc",
        "REPO.bazel",
        ".bazeliskrc",
        ".bazelignore",
        ".bazelversion",
    ] {
        let scratch = dx_test_scratch::tempdir("dx-changed-workspace-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, changed, "x\n").unwrap();
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            &workspace,
            &NeverQuery,
            &[],
            &[],
            None,
        )
        .expect("workspace input widens");
        assert_eq!(selection.targets, strings(&["//..."]), "{changed}");
        assert_eq!(selection.widened.len(), 1, "{changed}");
        assert_eq!(
            selection.widened[0].reason,
            format!("workspace input {changed}"),
            "{changed}"
        );
    }
}

#[test]
fn explicit_rc_files_widen_to_repository_without_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-explicit-rc-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "tools/ci.bazelrc", "x\n").unwrap();
    let selection = resolve_affected(
        &[change("tools/ci.bazelrc", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        &workspace,
        &NeverQuery,
        &["--bazelrc=tools/ci.bazelrc".to_owned()],
        &[],
        None,
    )
    .expect("explicit rc widens");
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "workspace input tools/ci.bazelrc"
    );
}

#[test]
fn imported_rc_files_widen_to_repository_without_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-rc-imports-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(
        &workspace,
        ".bazelrc",
        "import %workspace%/.dx/bazelrc\ntry-import %workspace%/user.bazelrc\n",
    )
    .unwrap();
    write(&workspace, "tools/BUILD.bazel", "").unwrap();
    write(
        &workspace,
        ".dx/bazelrc",
        "import \"%workspace%/tools/nested.bazelrc\"\nimport %workspace%/.bazelrc\n",
    )
    .unwrap();
    write(&workspace, "tools/nested.bazelrc", "build --x\n").unwrap();
    for changed in [".dx/bazelrc", "tools/nested.bazelrc"] {
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            &workspace,
            &NeverQuery,
            &[],
            &[],
            None,
        )
        .expect("imported rc widens");
        assert_eq!(selection.targets, strings(&["//..."]), "{changed}");
        assert_eq!(selection.widened.len(), 1, "{changed}");
        assert_eq!(
            selection.widened[0].reason,
            format!("workspace input {changed}"),
            "{changed}"
        );
    }
}

#[test]
fn any_rc_edit_widens_without_query() {
    let scratch = dx_test_scratch::tempdir("dx-changed-rc-edit-");
    let workspace = scratch.path();
    write(workspace, "BUILD.bazel", "").unwrap();
    write(workspace, ".bazelrc", "# tuned\nbuild --jobs 16\n").unwrap();
    let selection = resolve_affected(
        &[change(".bazelrc", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        &NeverQuery,
        &[],
        &[],
        None,
    )
    .expect("rc edit resolves");
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened[0].reason, "workspace input .bazelrc");
}

#[test]
fn unimported_rc_files_do_not_widen() {
    let scratch = dx_test_scratch::tempdir("dx-changed-rc-unimported-");
    let workspace = scratch.path().to_path_buf();
    write(&workspace, ".bazelrc", "build --x\n").unwrap();
    write(&workspace, "consumers/x/BUILD.bazel", "").unwrap();
    write(&workspace, "consumers/x/consumer.bazelrc", "build --y\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[(
        "//consumers/x:t",
        &["//consumers/x:consumer.bazelrc"],
    )])]);
    let selection = resolve_affected(
        &[change(
            "consumers/x/consumer.bazelrc",
            dx_adopt::ChangeKind::Modified,
        )],
        &BTreeSet::new(),
        &workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("owned");
    assert_eq!(selection.targets, strings(&["//consumers/x:t"]));
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn rc_import_paths_skips_unsafe_lines() {
    let content = "# import %workspace%/a.rc\n\
        import \"%workspace%/q.rc\"\n\
        try-import \\\n  %workspace%/c.rc\n\
        import /abs.rc\n\
        import %workspace%/../up.rc\n\
        import rel.rc\n\
        common %workspace%/z.rc\n";
    assert_eq!(rc_import_paths(content), strings(&["q.rc", "c.rc"]));
}

#[test]
fn a_bazel_wrapper_and_the_rc_files_it_loads_widen_to_repository() {
    for changed in ["tools/bazel", "ci.rc", "shared.rc", "local.rc"] {
        let scratch = dx_test_scratch::tempdir("dx-changed-wrapper-rc-");
        let workspace = scratch.path();
        write(workspace, "pkg/BUILD.bazel", "").unwrap();
        write(workspace, "tools/bazel", "x\n").unwrap();
        write(
            workspace,
            "ci.rc",
            "import %workspace%/shared.rc\ntry-import %workspace%/local.rc\n",
        )
        .unwrap();
        write(workspace, "shared.rc", "build -c opt\n").unwrap();
        dx_tree_digest::stamp_key::record_rc_sources(
            workspace,
            &dx_tree_digest::stamp_key::Host::current(),
            &[workspace.join("ci.rc")],
        )
        .unwrap();
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            workspace,
            &NeverQuery,
            &[],
            &[],
            None,
        )
        .expect("wrapper input widens");
        assert_eq!(selection.targets, strings(&["//..."]), "{changed}");
        assert_eq!(
            selection.widened[0].reason,
            format!("workspace input {changed}"),
            "{changed}"
        );
    }
}
