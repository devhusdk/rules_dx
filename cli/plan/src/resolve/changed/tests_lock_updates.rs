use super::affected::resolve_affected;
use super::tests_support::{change, graph, graph_with_kinds, hub_label};
use super::types::WidenedScope;
use crate::resolve::{FakeQuery, NeverQuery};
use dx_adopt::dependency_sets::Ecosystem;
use dx_test_scratch::write;
use dx_testing::cli::strings;

use super::tests_lock_inputs::{base, cargo_lock, crate_workspace};
use super::tests_module_edits::write_registry;

#[test]
fn files_bazel_does_not_read_select_nothing() {
    let scratch = dx_test_scratch::scratch("dx-changed-not-read-").unwrap();
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"root\")\n").unwrap();
    write(workspace, ".bazelrc", "build --x\n").unwrap();
    write(workspace, "sub/MODULE.bazel", "module(name = \"sub\")\n").unwrap();
    write(
        workspace,
        "deps/go.MODULE.bazel",
        "bazel_dep(name = \"x\")\n",
    )
    .unwrap();
    write(workspace, ".bazelrc.user", "build --y\n").unwrap();
    write(workspace, "sub/.bazelversion", "8.0.0\n").unwrap();
    for changed in [
        "sub/MODULE.bazel",
        "deps/go.MODULE.bazel",
        ".bazelrc.user",
        "sub/.bazelversion",
    ] {
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
            workspace,
            &NeverQuery,
            &[],
            &[],
            Some(base()),
        )
        .expect("unread file resolves");
        assert_eq!(selection.targets, Vec::<String>::new(), "{changed}");
        assert_eq!(selection.widened, Vec::<WidenedScope>::new(), "{changed}");
    }
}

#[test]
fn files_module_extensions_watch_widen_to_repository() {
    let scratch = dx_test_scratch::scratch("dx-changed-watched-").unwrap();
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"root\")\n").unwrap();
    write(
        workspace,
        "MODULE.bazel.lock",
        r#"{"moduleExtensions": {"//x:ext.bzl%ext": {"general": {"recordedInputs": ["REPO_MAPPING:,a a", "FILE:@@//third_party/spec.json 0a1b", "FILE:@@//:root.json 2c3d"]}}}}"#,
    )
    .unwrap();
    write(workspace, "third_party/spec.json", "{}\n").unwrap();
    write(workspace, "root.json", "{}\n").unwrap();
    for changed in ["third_party/spec.json", "root.json"] {
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
            workspace,
            &NeverQuery,
            &[],
            &[],
            None,
        )
        .expect("watched file widens");
        assert_eq!(selection.targets, strings(&["//..."]), "{changed}");
        assert_eq!(
            selection.widened[0].reason,
            format!("workspace input {changed}"),
            "{changed}"
        );
    }
}

#[test]
fn lock_update_behind_a_toolchain_widens_to_everything() {
    let scratch = crate_workspace("dx-changed-toolchain-lock-");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&cargo_lock("1.0.1")),
        graph_with_kinds(&[
            (
                "//tc:prost_impl",
                "rust_library",
                &["@@rules_rs++crate+crates//serde:serde"],
            ),
            ("//tc:prost", "toolchain", &["//tc:prost_impl"]),
            ("//a:lib", "rust_library", &[]),
        ]),
    ]);
    let selection = resolve_affected(
        &[change(
            Ecosystem::Cargo.lockfile(),
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("lock widens");
    assert_eq!(
        selection.widened,
        [
            WidenedScope {
                scope: "//...".to_owned(),
                reason: format!(
                    "changed crates in {} reach toolchain //tc:prost",
                    Ecosystem::Cargo.lockfile()
                ),
                repos: Vec::new(),
            },
            WidenedScope {
                scope: format!("rdeps(//..., {})", hub_label("cargo", "//serde")),
                reason: format!("changed crates in {}", Ecosystem::Cargo.lockfile()),
                repos: vec![hub_label("cargo", "//serde")],
            },
        ]
    );
}

#[test]
fn pnpm_lock_update_selects_only_users_of_changed_packages() {
    let scratch = dx_test_scratch::scratch("dx-changed-pnpm-lock-").unwrap();
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        &[
            "bazel_dep(name = \"aspect_rules_js\", version = \"1.0\")\n".to_owned(),
            "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n".to_owned(),
            format!(
                "npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:{}\")\n",
                Ecosystem::Npm.lockfile()
            ),
        ]
        .concat(),
    )
    .unwrap();
    write_registry(
        workspace,
        &[("aspect_rules_js", "module(name = \"aspect_rules_js\")\n")],
    );
    write(workspace, "BUILD.bazel", "").unwrap();
    let lock = |lodash: &str| {
        format!(
            "lockfileVersion: '9.0'\n\npackages:\n\n  left-pad@1.0.0:\n    resolution: {{integrity: sha512-a}}\n\n  lodash@{lodash}:\n    resolution: {{integrity: sha512-b}}\n"
        )
    };
    write(workspace, Ecosystem::Npm.lockfile(), &lock("4.1.0")).unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&lock("4.0.0")),
        graph(&[
            ("//a:lib", &["@@aspect_rules_js++npm+npm//lodash:pkg"]),
            ("//b:lib", &["@@aspect_rules_js++npm+npm//left-pad:pkg"]),
        ]),
    ]);
    let selection = resolve_affected(
        &[change(
            Ecosystem::Npm.lockfile(),
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("pnpm lock narrows");
    assert_eq!(
        selection.targets,
        strings(&["@@aspect_rules_js++npm+npm//lodash:pkg"])
    );
    assert_eq!(
        selection.widened,
        [WidenedScope {
            scope: format!("rdeps(//..., {})", hub_label("npm", "//lodash")),
            reason: format!("changed crates in {}", Ecosystem::Npm.lockfile()),
            repos: vec![hub_label("npm", "//lodash")],
        }]
    );
}

#[test]
fn lock_update_nothing_uses_selects_nothing_but_names_its_crates() {
    let scratch = crate_workspace("dx-changed-unused-lock-");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&cargo_lock("1.0.1")),
        graph(&[("//b:lib", &["@@rules_rs++crate+crates//itoa:itoa"])]),
    ]);
    let selection = resolve_affected(
        &[change(
            Ecosystem::Cargo.lockfile(),
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("lock narrows");
    assert!(selection.targets.is_empty(), "{:?}", selection.targets);
    assert_eq!(
        selection.widened,
        [WidenedScope {
            scope: format!("rdeps(//..., {})", hub_label("cargo", "//serde")),
            reason: format!("changed crates in {}", Ecosystem::Cargo.lockfile()),
            repos: vec![hub_label("cargo", "//serde")],
        }]
    );
}

#[test]
fn unknown_lock_format_still_widens() {
    let scratch = crate_workspace("dx-changed-unknown-lock-");
    let workspace = scratch.path();
    write(workspace, "x.lock", "x\n").unwrap();
    let selection = resolve_affected(
        &[change("x.lock", dx_adopt::ChangeKind::Modified)],
        workspace,
        &NeverQuery,
        &[],
        &[],
        Some(base()),
    )
    .expect("unknown lock widens");
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened[0].reason, "workspace input x.lock");
    assert_eq!(selection.widened[0].repos, Vec::<String>::new());
}

#[test]
fn added_deleted_or_unparsable_cargo_lock_widens() {
    use std::fs;
    let scratch = crate_workspace("dx-changed-added-lock-");
    let workspace = scratch.path();
    let modified = [change(
        Ecosystem::Cargo.lockfile(),
        dx_adopt::ChangeKind::Modified,
    )];
    let added = FakeQuery::new(vec![FakeQuery::failed(&format!(
        "fatal: path '{}' exists on disk, but not in 'base'\n",
        Ecosystem::Cargo.lockfile()
    ))]);
    let added_selection = resolve_affected(&modified, workspace, &added, &[], &[], Some(base()))
        .expect("added widens");
    assert_eq!(added_selection.targets, strings(&["//..."]));
    assert_eq!(
        added_selection.widened[0].reason,
        format!("workspace input {}", Ecosystem::Cargo.lockfile())
    );

    let unparsable = FakeQuery::new(vec![FakeQuery::ok("not toml [[[")]);
    let unparsable_selection =
        resolve_affected(&modified, workspace, &unparsable, &[], &[], Some(base()))
            .expect("unparsable widens");
    assert_eq!(unparsable_selection.targets, strings(&["//..."]));
    assert!(
        unparsable_selection.widened[0].reason.starts_with(&format!(
            "cannot read {}: invalid lock",
            Ecosystem::Cargo.lockfile()
        )),
        "{:?}",
        unparsable_selection.widened
    );

    let broken = FakeQuery::new(vec![FakeQuery::failed("fatal: bad object base\n")]);
    let broken_selection = resolve_affected(&modified, workspace, &broken, &[], &[], Some(base()))
        .expect("git widens");
    assert_eq!(
        broken_selection.widened[0].reason,
        format!(
            "cannot read {}: git show failed: fatal: bad object base (exit 2)",
            Ecosystem::Cargo.lockfile()
        )
    );

    let no_base_selection = resolve_affected(&modified, workspace, &NeverQuery, &[], &[], None)
        .expect("no base widens");
    assert_eq!(
        no_base_selection.widened[0].reason,
        format!("workspace input {}", Ecosystem::Cargo.lockfile())
    );

    fs::remove_file(workspace.join(Ecosystem::Cargo.lockfile())).expect("remove");
    let deleted_selection = resolve_affected(
        &[change(
            Ecosystem::Cargo.lockfile(),
            dx_adopt::ChangeKind::Deleted,
        )],
        workspace,
        &NeverQuery,
        &[],
        &[],
        Some(base()),
    )
    .expect("deleted widens");
    assert_eq!(deleted_selection.targets, strings(&["//..."]));
    assert_eq!(
        deleted_selection.widened[0].reason,
        format!("workspace input {}", Ecosystem::Cargo.lockfile())
    );
}

#[test]
fn lock_that_is_a_rule_input_keeps_its_owner() {
    let scratch = crate_workspace("dx-changed-owned-lock-");
    let workspace = scratch.path();
    write(workspace, "BUILD.bazel", "").unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&cargo_lock("1.0.1")),
        graph(&[
            (
                "//:vendor",
                &[&format!("//:{}", Ecosystem::Cargo.lockfile())],
            ),
            ("//a:lib", &["@@rules_rs++crate+crates//serde:serde"]),
            ("//b:lib", &["//b:b.rs"]),
        ]),
    ]);
    let selection = resolve_affected(
        &[change(
            Ecosystem::Cargo.lockfile(),
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("owned lock narrows");
    assert_eq!(
        selection.targets,
        strings(&["//:vendor", "@@rules_rs++crate+crates//serde:serde"])
    );
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(query.calls().len(), 2, "one git show and one graph query");
}
