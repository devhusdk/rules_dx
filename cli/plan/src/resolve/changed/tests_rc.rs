use super::affected::resolve_affected;
use super::tests_support::{change, graph};
use super::types::{AffectedSelection, WidenedScope};
use super::workspace_inputs::rc_import_paths;
use crate::resolve::{FakeQuery, NeverQuery};
use dx_adopt::dependency_sets::Ecosystem;
use dx_test_scratch::write;
use dx_testing::cli::strings;

use super::tests_lock_inputs::base;

#[test]
fn workspace_inputs_widen_to_repository_without_query() {
    for changed in [
        "MODULE.bazel",
        "MODULE.bazel.lock",
        Ecosystem::Cargo.lockfile(),
        ".bazelrc",
        "REPO.bazel",
        ".bazeliskrc",
        ".bazelignore",
        ".bazelversion",
    ] {
        let scratch = dx_test_scratch::scratch("dx-changed-workspace-").unwrap();
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, changed, "x\n").unwrap();
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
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
    let scratch = dx_test_scratch::scratch("dx-changed-explicit-rc-").unwrap();
    let workspace = scratch.path().to_path_buf();
    write(&workspace, "pkg/BUILD.bazel", "").unwrap();
    write(&workspace, "tools/ci.bazelrc", "x\n").unwrap();
    let selection = resolve_affected(
        &[change("tools/ci.bazelrc", dx_adopt::ChangeKind::Modified)],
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
    let scratch = dx_test_scratch::scratch("dx-changed-rc-imports-").unwrap();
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

pub(super) fn rc_edit(prefix: &str, base_rc: &str, head_rc: &str) -> (AffectedSelection, usize) {
    let scratch = dx_test_scratch::scratch(prefix).unwrap();
    let workspace = scratch.path();
    write(workspace, "BUILD.bazel", "").unwrap();
    write(workspace, ".bazelrc", head_rc).unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(base_rc),
        graph(&[("//:rc_test", &["//:.bazelrc"])]),
    ]);
    let selection = resolve_affected(
        &[change(".bazelrc", dx_adopt::ChangeKind::Modified)],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("rc edit resolves");
    (selection, query.calls().len())
}

#[test]
fn rc_edits_to_inert_flags_select_only_rc_users() {
    let (selection, calls) = rc_edit(
        "dx-changed-rc-inert-",
        "build --config=strict\nbuild --jobs=8\n",
        "# tuned\nbuild --config=strict\nbuild --jobs 16 --disk_cache=~/.cache/d\n",
    );
    assert_eq!(selection.targets, strings(&["//:rc_test"]));
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(calls, 2);
}

#[test]
fn dx_rc_cache_gc_cap_selects_nothing_to_lint() {
    let scratch = dx_test_scratch::scratch("dx-changed-dx-rc-gc-").unwrap();
    let workspace = scratch.path();
    write(workspace, "pkg/BUILD.bazel", "").unwrap();
    write(workspace, "pkg/main.rs", "fn main() {}\n").unwrap();
    write(workspace, ".bazelrc", "import %workspace%/.dx/bazelrc\n").unwrap();
    write(
        workspace,
        ".dx/bazelrc",
        "common --check_direct_dependencies=error\ncommon --repo_contents_cache_gc_max_size=100G\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![FakeQuery::ok(
        "common --check_direct_dependencies=error\n",
    )]);
    let selection = resolve_affected(
        &[change(".dx/bazelrc", dx_adopt::ChangeKind::Modified)],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("gc cap resolves");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(selection.aspect_widened, []);
}

#[test]
fn rc_edits_to_build_flags_widen() {
    let (selection, calls) = rc_edit(
        "dx-changed-rc-build-",
        "build --config=strict\nbuild --jobs=8\n",
        "build --config=strict\nbuild --jobs=8 --copt=-O2\n",
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened[0].reason, "workspace input .bazelrc");
    assert_eq!(calls, 1);
}

#[test]
fn unimported_rc_files_do_not_widen() {
    let scratch = dx_test_scratch::scratch("dx-changed-rc-unimported-").unwrap();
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
