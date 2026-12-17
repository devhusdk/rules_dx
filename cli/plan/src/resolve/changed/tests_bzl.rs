use super::baseline::Baseline;
use super::tests_aspects::aspect_widened;
use super::tests_support::{change, graph, graph_with_kinds, resolve_affected};
use super::tests_toolchains::toolchain;
use super::types::{AffectedSelection, AspectWidening, WidenedScope};
use crate::resolve::FakeQuery;
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::path::{Path, PathBuf};

pub(super) fn bzl_workspace(prefix: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(prefix);
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(workspace, "tools/BUILD.bazel", "").unwrap();
    write(workspace, "tools/defs.bzl", "x = 1\n").unwrap();
    write(
        workspace,
        "app/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    write(workspace, "app/main.py", "x = 1\n").unwrap();
    scratch
}

pub(super) fn bzl_resolve(
    workspace: &Path,
    changes: &[dx_adopt::GitChange],
    query: &FakeQuery,
    aspects: &[&str],
) -> AffectedSelection {
    let selection = resolve_affected(
        changes,
        &BTreeSet::new(),
        workspace,
        query,
        &[],
        &strings(aspects),
        None,
    )
    .expect("bzl resolves");
    for (argv, _) in query.calls() {
        assert!(
            !argv.iter().any(|arg| arg.contains("rbuildfiles")),
            "{argv:?}"
        );
    }
    selection
}

pub(super) fn widened(entries: &[(&str, &str)]) -> Vec<WidenedScope> {
    entries
        .iter()
        .map(|entry| {
            let (scope, reason) = (&entry.0, &entry.1);
            WidenedScope {
                scope: (*scope).to_owned(),
                reason: (*reason).to_owned(),
                repos: Vec::new(),
            }
        })
        .collect()
}

#[test]
fn bzl_loaded_by_one_package_selects_only_that_package() {
    let scratch = bzl_workspace("dx-changed-bzl-one-");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "loads tools/defs.bzl")])
    );
    assert_eq!(query.calls().len(), 1);
}

#[test]
fn scl_loaded_through_bzl_selects_only_that_package() {
    let scratch = bzl_workspace("dx-changed-scl-one-");
    let workspace = scratch.path();
    write(workspace, "tools/x.scl", "X = 1\n").unwrap();
    write(workspace, "tools/defs.bzl", "load(\":x.scl\", \"X\")\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/x.scl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "loads tools/x.scl")])
    );
}

#[test]
fn deleted_scl_selects_packages_that_still_load_it() {
    let scratch = bzl_workspace("dx-changed-scl-deleted-");
    let workspace = scratch.path();
    write(
        workspace,
        "app/BUILD.bazel",
        "load(\"//tools:x.scl\", \"X\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(Vec::new()).holding(&["bazel_tools"]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/x.scl", dx_adopt::ChangeKind::Deleted)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "loads tools/x.scl")])
    );
}

#[test]
fn bzl_loaded_by_nothing_selects_nothing() {
    let scratch = bzl_workspace("dx-changed-bzl-none-");
    let workspace = scratch.path();
    write(workspace, "app/BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert!(selection.targets.is_empty(), "{:?}", selection.targets);
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn bzl_owned_by_a_rule_keeps_its_owner() {
    let scratch = bzl_workspace("dx-changed-bzl-owned-");
    let workspace = scratch.path();
    write(workspace, "app/BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![graph(&[("//tools:defs", &["//tools:defs.bzl"])])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//tools:defs"]));
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
}

#[test]
fn bzl_used_by_module_extension_selects_its_users() {
    let scratch = bzl_workspace("dx-changed-bzl-extension-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools:defs.bzl\", \"x\")\nuse_repo(x, \"xr\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![graph(&[
        ("//app:a", &["@@+x+xr//:lib"]),
        ("//app:b", &["@@+x2+other//:lib", "@@rules_cc+//:cc"]),
        ("//app:c", &["@@+xy+other//:lib"]),
    ])])
    .holding(&["+x+xr", "+x2+other", "+xy+other", "rules_cc+"]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(
        selection.targets,
        strings(&["//app:all", "@@+x+xr//:lib", "@@+x2+other//:lib"])
    );
    assert_eq!(
        selection.widened,
        [
            WidenedScope {
                scope: "//app:all".to_owned(),
                reason: "loads tools/defs.bzl".to_owned(),
                repos: Vec::new(),
            },
            WidenedScope {
                scope: "rdeps(//..., @@+x+*)".to_owned(),
                reason: "changed module extension x in tools/defs.bzl".to_owned(),
                repos: strings(&["@@+x+*"]),
            }
        ]
    );
}

#[test]
fn extension_helper_bzl_widens_when_its_repos_register_toolchains() {
    let scratch = bzl_workspace("dx-changed-bzl-helper-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\nuse_repo(x, \"xr\")\nregister_toolchains(\"@xr//:all\")\n",
    )
    .unwrap();
    write(workspace, "tools/ext.bzl", "load(\":defs.bzl\", \"x\")\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened,
        widened(&[("//...", "module extension input tools/defs.bzl")])
    );
}

#[test]
fn compared_extension_and_toolchain_input_bzl_selects_its_loaders_and_toolchain_users() {
    let scratch = bzl_workspace("dx-changed-bzl-compared-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"demo\")\nx = use_extension(\"//tools:ext.bzl\", \"x\")\nuse_repo(x, \"xr\")\nregister_toolchains(\"@xr//:all\", \"//tc:all\")\n",
    )
    .unwrap();
    write(workspace, "tools/ext.bzl", "load(\":defs.bzl\", \"x\")\n").unwrap();
    write(
        workspace,
        "tc/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        graph_with_kinds(&[
            ("//tc:linter", "toolchain", &[]),
            ("//app:lint_test", "sh_test", &[]),
        ]),
        FakeQuery::ok(&toolchain("//tc:linter", "//tc:linter_type", "//tc:impl")),
        FakeQuery::ok("//app:lint_test\n"),
    ]);
    let selection = resolve_affected(
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        &query,
        &[],
        &[],
        Some(&Baseline::default()),
    )
    .expect("bzl resolves");
    assert_eq!(
        selection.targets,
        strings(&["//app:all", "//app:lint_test", "//tc:all"])
    );
    assert_eq!(
        selection.widened,
        vec![
            WidenedScope {
                scope: "//app:all".to_owned(),
                reason: "loads tools/defs.bzl".to_owned(),
                repos: Vec::new(),
            },
            WidenedScope {
                scope: "//tc:all".to_owned(),
                reason: "loads tools/defs.bzl".to_owned(),
                repos: Vec::new(),
            },
            WidenedScope {
                scope: "rdeps(//..., //tc:linter_type)".to_owned(),
                reason: "packages that load changed .bzl files reach toolchain //tc:linter"
                    .to_owned(),
                repos: strings(&["//tc:linter_type"]),
            },
        ]
    );
}

#[test]
fn aspect_input_bzl_widens_only_aspects() {
    let scratch = bzl_workspace("dx-changed-bzl-aspect-");
    let workspace = scratch.path();
    write(
        workspace,
        "core/quality/aspects.bzl",
        "load(\"//tools:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &["@demo//core/quality:aspects.bzl%lint_aspect"],
    );
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "loads tools/defs.bzl")])
    );
    assert_eq!(
        selection.aspect_widened,
        aspect_widened(
            "aspect input tools/defs.bzl",
            "@demo//core/quality:aspects.bzl%lint_aspect"
        )
    );
}

#[test]
fn shared_quality_core_widens_every_family_that_loads_it() {
    let scratch = bzl_workspace("dx-changed-shared-core-");
    let workspace = scratch.path();
    write(workspace, "core/resources.bzl", "R = 1\n").unwrap();
    write(
        workspace,
        "core/quality/real_core.bzl",
        "load(\"//core:resources.bzl\", \"R\")\n",
    )
    .unwrap();
    for family in ["rust", "python"] {
        write(
            workspace,
            &format!("core/quality/families/{family}.bzl"),
            "load(\"//core/quality:real_core.bzl\", \"x\")\n",
        )
        .unwrap();
    }
    write(
        workspace,
        "core/quality/BUILD.bazel",
        "load(\":families/rust.bzl\", \"x\")\n",
    )
    .unwrap();
    for core in ["core/resources.bzl", "core/quality/real_core.bzl"] {
        let query = FakeQuery::new(vec![graph(&[("//app:lib", &["//app:main.py"])])]);
        let selection = bzl_resolve(
            workspace,
            &[change(core, dx_adopt::ChangeKind::Modified)],
            &query,
            &[
                "@demo//core/quality:families/rust.bzl%lint",
                "@demo//core/quality:families/python.bzl%lint",
            ],
        );
        assert_eq!(
            selection.targets,
            strings(&["//core/quality:all"]),
            "{core}"
        );
        assert_eq!(
            selection.aspect_widened,
            [AspectWidening {
                reason: format!("aspect input {core}"),
                aspects: BTreeSet::from([
                    "@demo//core/quality:families/python.bzl%lint".to_owned(),
                    "@demo//core/quality:families/rust.bzl%lint".to_owned(),
                ]),
            }],
            "{core}"
        );
    }
}

#[test]
fn toolchain_input_bzl_widens() {
    let scratch = bzl_workspace("dx-changed-bzl-toolchain-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"demo\")\nregister_toolchains(\"//tools/tc:all\")\n",
    )
    .unwrap();
    write(
        workspace,
        "tools/tc/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened,
        widened(&[("//...", "toolchain input tools/defs.bzl")])
    );
}

#[test]
fn unreadable_module_widens_bzl_changes() {
    let scratch = bzl_workspace("dx-changed-bzl-bad-module-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \n").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened.len(), 1);
    assert!(
        selection.widened[0]
            .reason
            .starts_with("cannot read load graph: MODULE.bazel"),
        "{:?}",
        selection.widened
    );
}

#[test]
fn unparsable_build_file_widens_bzl_changes() {
    let scratch = bzl_workspace("dx-changed-bzl-bad-build-");
    let workspace = scratch.path();
    write(workspace, "app/BUILD.bazel", "load(\"//tools:defs.bzl\"\n").unwrap();
    let query = FakeQuery::new(vec![graph(&[])]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].scope, "//...");
    assert!(
        selection.widened[0]
            .reason
            .starts_with("cannot read load graph: app/BUILD.bazel"),
        "{:?}",
        selection.widened
    );
}

#[test]
fn deleted_bzl_loaded_by_nothing_selects_nothing() {
    let scratch = bzl_workspace("dx-changed-bzl-deleted-");
    let workspace = scratch.path();
    let query = FakeQuery::new(Vec::new()).holding(&["bazel_tools"]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/gone.bzl", dx_adopt::ChangeKind::Deleted)],
        &query,
        &[],
    );
    assert!(selection.targets.is_empty(), "{:?}", selection.targets);
    assert_eq!(selection.widened, Vec::<WidenedScope>::new());
    assert_eq!(query.calls(), Vec::<(Vec<String>, PathBuf)>::new());
}

#[test]
fn deleted_bzl_still_loaded_selects_its_loader() {
    use std::fs;
    let scratch = bzl_workspace("dx-changed-bzl-deleted-loaded-");
    let workspace = scratch.path();
    fs::remove_file(workspace.join("tools/defs.bzl")).expect("remove");
    let query = FakeQuery::new(Vec::new()).holding(&["bazel_tools"]);
    let selection = bzl_resolve(
        workspace,
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Deleted)],
        &query,
        &[],
    );
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "loads tools/defs.bzl")])
    );
}

#[test]
fn mixed_bzl_and_source_changes_get_per_package_reasons() {
    let scratch = bzl_workspace("dx-changed-bzl-mixed-");
    let workspace = scratch.path();
    write(workspace, "tools/more.bzl", "y = 1\n").unwrap();
    write(workspace, "BUILD", "load(\"//tools:more.bzl\", \"y\")\n").unwrap();
    write(
        workspace,
        "lib/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\nload(\"//tools:more.bzl\", \"y\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![graph(&[("//app:bin", &["//app:main.py"])])]);
    let selection = bzl_resolve(
        workspace,
        &[
            change("tools/more.bzl", dx_adopt::ChangeKind::Added),
            change("app/main.py", dx_adopt::ChangeKind::Modified),
            change("tools/defs.bzl", dx_adopt::ChangeKind::Modified),
        ],
        &query,
        &[],
    );
    assert_eq!(
        selection.targets,
        strings(&["//:all", "//app:all", "//app:bin", "//lib:all"])
    );
    assert_eq!(
        selection.widened,
        widened(&[
            ("//:all", "loads tools/more.bzl"),
            ("//app:all", "loads tools/defs.bzl"),
            ("//lib:all", "loads tools/defs.bzl, tools/more.bzl"),
        ])
    );
    assert_eq!(query.calls().len(), 1);
}
