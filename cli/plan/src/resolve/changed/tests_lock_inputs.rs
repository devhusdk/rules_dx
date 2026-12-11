use super::affected::resolve_affected;
use super::tests_support::{RULES_RS, change, graph, hub_label, manifest_of};
use super::types::WidenedScope;
use super::workspace_inputs::module_inputs_of;
use crate::resolve::lock_inputs::{self, LockKind};
use crate::resolve::{FakeQuery, NeverQuery, QueryResult};
use dx_adopt::dependency_sets::Ecosystem;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::path::Path;

use super::tests_module_edits::write_registry;

pub(super) fn widens_as_workspace_input(workspace: &Path, changed: &str) {
    let selection = resolve_affected(
        &[change(changed, dx_adopt::ChangeKind::Modified)],
        workspace,
        &NeverQuery,
        &[],
        &[],
        Some(base()),
    )
    .expect("module input widens");
    assert_eq!(selection.targets, strings(&["//..."]), "{changed}");
    assert_eq!(selection.widened.len(), 1, "{changed}");
    assert_eq!(
        selection.widened[0].reason,
        format!("workspace input {changed}"),
        "{changed}"
    );
}

#[test]
fn files_of_unresolved_extensions_widen_without_query() {
    let scratch = dx_test_scratch::scratch("dx-changed-module-inputs-").unwrap();
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        &[
            "module(name = \"demo\")\n".to_owned(),
            "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n".to_owned(),
            format!(
                "npm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:{}\")\n",
                Ecosystem::Npm.lockfile()
            ),
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n".to_owned(),
            format!(
                "go_deps.from_file(go_mod = \"//third_party/go:{}\")\n",
                manifest_of(Ecosystem::Go)
            ),
            "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n".to_owned(),
            format!(
                "maven.install(lock_file = \"//third_party/jvm:{}\")\n",
                Ecosystem::Maven.lockfile()
            ),
            "pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\n".to_owned(),
            "pip.parse(hub_name = \"pypi\", requirements_lock = \"//:requirements_lock.txt\")\n".to_owned(),
            "pip.parse(hub_name = \"pypi\", requirements_by_platform = {\"//py:requirements_linux.txt\": \"linux_*\"})\n".to_owned(),
            "include(\"//deps:go.MODULE.bazel\")\n".to_owned(),
        ].concat(),
    ).unwrap();
    write(
        workspace,
        "deps/go.MODULE.bazel",
        "bazel_dep(name = \"rules_go\", version = \"0.50.0\")\n",
    )
    .unwrap();
    write(workspace, "py/requirements_linux.txt", "x\n").unwrap();
    widens_as_workspace_input(workspace, "py/requirements_linux.txt");
    write(
        workspace,
        "deps/go.MODULE.bazel",
        "bazel_dep(name = \"rules_go\", version = \"0.51.0\")\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![FakeQuery::ok(
        "bazel_dep(name = \"rules_go\", version = \"0.50.0\")\n",
    )]);
    let selection = resolve_affected(
        &[change(
            "deps/go.MODULE.bazel",
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("included segment bump widens");
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "workspace input MODULE.bazel.lock"
    );
    assert_eq!(query.calls().len(), 1);
}

#[test]
fn crate_annotation_patches_and_build_files_widen() {
    let scratch = crate_workspace("dx-changed-crate-annotation-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"demo\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.annotation(crate = \"serde\", patches = [\"//third_party:serde.patch\"], additive_build_file = \"//third_party:serde.BUILD\")\n",
    ).unwrap();
    write(workspace, "third_party/serde.patch", "x\n").unwrap();
    write(workspace, "third_party/serde.BUILD", "x\n").unwrap();
    for changed in ["third_party/serde.patch", "third_party/serde.BUILD"] {
        widens_as_workspace_input(workspace, changed);
    }
}

#[test]
fn unnamed_lock_files_and_crate_manifests_stay_ordinary_files() {
    let scratch = crate_workspace("dx-changed-unnamed-lock-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        &format!(
            "module(name = \"demo\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(cargo_lock = \"//:{}\", cargo_toml = \"//a:{}\")\n",
            Ecosystem::Cargo.lockfile(),
            manifest_of(Ecosystem::Cargo)
        ),
    ).unwrap();
    write(
        workspace,
        &format!("a/{}", manifest_of(Ecosystem::Cargo)),
        "[package]\n",
    )
    .unwrap();
    write(workspace, "b/package-lock.json", "{}\n").unwrap();
    for (changed, owner) in [
        (format!("a/{}", manifest_of(Ecosystem::Cargo)), "//a:lib"),
        ("b/package-lock.json".to_owned(), "//b:lib"),
    ] {
        let query = FakeQuery::new(vec![graph(&[
            (
                "//a:lib",
                &[&format!("//a:{}", manifest_of(Ecosystem::Cargo))],
            ),
            ("//b:lib", &["//b:package-lock.json"]),
        ])]);
        let selection = resolve_affected(
            &[change(&changed, dx_adopt::ChangeKind::Modified)],
            workspace,
            &query,
            &[],
            &[],
            Some(base()),
        )
        .expect("ordinary file");
        assert_eq!(selection.targets, strings(&[owner]), "{changed}");
        assert!(
            selection.widened.is_empty(),
            "{changed}: {:?}",
            selection.widened
        );
    }
}

#[test]
fn well_known_lock_names_widen_when_module_bazel_is_unreadable() {
    let scratch = dx_test_scratch::scratch("dx-changed-fallback-inputs-").unwrap();
    let workspace = scratch.path();
    write(workspace, "web/BUILD.bazel", "").unwrap();
    write(
        workspace,
        &format!("web/{}", Ecosystem::Npm.lockfile()),
        "x\n",
    )
    .unwrap();
    widens_as_workspace_input(workspace, &format!("web/{}", Ecosystem::Npm.lockfile()));
    write(
        workspace,
        "MODULE.bazel",
        "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(pnpm_lock = LOCK)\n",
    ).unwrap();
    widens_as_workspace_input(workspace, &format!("web/{}", Ecosystem::Npm.lockfile()));
    write(workspace, "MODULE.bazel", "module(name = \n").unwrap();
    widens_as_workspace_input(workspace, &format!("web/{}", Ecosystem::Npm.lockfile()));
}

pub(super) fn crate_module() -> String {
    format!(
        "bazel_dep(name = \"rules_rs\", version = \"1.0\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(\n    cargo_lock = \"//:{}\",\n    cargo_toml = \"//:Cargo.toml\",\n)\n",
        Ecosystem::Cargo.lockfile()
    )
}

pub(super) fn cargo_lock(serde: &str) -> String {
    format!(
        "version = 3\n\n[[package]]\nname = \"serde\"\nversion = \"{serde}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
    )
}

#[test]
fn included_segment_crate_hubs_count_as_lock_inputs() {
    let scratch = dx_test_scratch::scratch("dx-changed-segment-hubs-").unwrap();
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "include(\"//deps:rust.MODULE.bazel\")\n",
    )
    .unwrap();
    write(workspace, "deps/BUILD.bazel", "").unwrap();
    write(workspace, "deps/rust.MODULE.bazel", &crate_module()).unwrap();
    let (hubs, _) = module_inputs_of(workspace);
    assert_ne!(
        lock_inputs::classify(Ecosystem::Cargo.lockfile(), &hubs),
        LockKind::Unknown
    );
}

#[test]
fn root_extension_binding_does_not_reach_a_segment() {
    let scratch = dx_test_scratch::scratch("dx-changed-segment-binding-").unwrap();
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ninclude(\"//deps:rust.MODULE.bazel\")\n",
    ).unwrap();
    write(workspace, "deps/BUILD.bazel", "").unwrap();
    write(
        workspace,
        "deps/rust.MODULE.bazel",
        &format!(
            "crate.from_cargo(cargo_lock = \"//:{}\")\n",
            Ecosystem::Cargo.lockfile()
        ),
    )
    .unwrap();
    let (hubs, _) = module_inputs_of(workspace);
    assert_eq!(
        lock_inputs::classify(Ecosystem::Cargo.lockfile(), &hubs),
        LockKind::Unknown
    );
}

pub(super) fn crate_workspace(prefix: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::scratch(prefix).unwrap();
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", &crate_module()).unwrap();
    write(workspace, "a/BUILD.bazel", "").unwrap();
    write(workspace, "b/BUILD.bazel", "").unwrap();
    write(workspace, Ecosystem::Cargo.lockfile(), &cargo_lock("1.0.2")).unwrap();
    write_registry(workspace, &[RULES_RS]);
    scratch
}

pub(super) fn crate_graph() -> QueryResult {
    graph(&[
        ("//a:lib", &["@@rules_rs++crate+crates//serde:serde"]),
        ("//a:t", &["//a:lib"]),
        (
            "//b:lib",
            &["@@rules_rs++crate+crates//itoa:itoa", "//b:b.rs"],
        ),
    ])
}

pub(super) fn base() -> (&'static Path, &'static str) {
    (Path::new("git"), "base")
}

#[test]
fn lock_update_widens_when_the_extension_module_has_no_registry_module_file() {
    let scratch = crate_workspace("dx-changed-unregistered-lock-");
    let workspace = scratch.path();
    write_registry(workspace, &[]);
    let query = FakeQuery::new(vec![FakeQuery::ok(&cargo_lock("1.0.1")), crate_graph()]);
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
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "changed @@rules_rs++crate+* belongs to module rules_rs, which has no registry MODULE.bazel"
    );
}

#[test]
fn one_crate_cargo_lock_update_selects_only_its_users() {
    let scratch = crate_workspace("dx-changed-cargo-lock-");
    let workspace = scratch.path();
    let query = FakeQuery::new(vec![FakeQuery::ok(&cargo_lock("1.0.1")), crate_graph()]);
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
    assert_eq!(
        selection.targets,
        strings(&["@@rules_rs++crate+crates//serde:serde"])
    );
    assert_eq!(
        selection.widened,
        [WidenedScope {
            scope: format!("rdeps(//..., {})", hub_label("cargo", "//serde")),
            reason: format!("changed crates in {}", Ecosystem::Cargo.lockfile()),
            repos: vec![hub_label("cargo", "//serde")],
        }]
    );
    let graph = selection.graph.as_ref().expect("graph");
    assert_eq!(graph.affected(&selection.targets), ["//a:lib", "//a:t"]);
    let calls = query.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].0,
        strings(&[
            "git",
            "show",
            &format!("base:./{}", Ecosystem::Cargo.lockfile())
        ])
    );
}
