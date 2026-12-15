use super::baseline::{Baseline, ModuleState};
use super::tests_support::{change, graph, graph_with_kinds, manifest_of, resolve_affected};
use super::workspace_inputs::{ModuleInputCache, module_inputs_of, watched_lock_files};
use crate::resolve::lock_inputs::{self, LockKind};
use crate::resolve::{FakeQuery, QueryResult};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use dx_adopt::dependency_sets::Ecosystem;
use dx_test_scratch::write;
use dx_testing::cli::{graph_rule_of_kind, strings};
use std::path::Path;

fn lock_change(workspace: &Path, changed: &str, repos: &[&str]) -> Vec<String> {
    let query = FakeQuery::new(vec![crate_graph()]);
    let repos: BTreeSet<String> = repos.iter().map(ToString::to_string).collect();
    let selection = resolve_affected(
        &[change(changed, dx_adopt::ChangeKind::Modified)],
        &repos,
        workspace,
        &query,
        &[],
        &[],
        None,
    )
    .expect("lock input resolves");
    let graph = selection.graph.as_ref().expect("graph");
    graph.affected(&selection.targets)
}

#[test]
fn a_lock_file_selects_its_owners_and_the_users_of_changed_repos() {
    let scratch = crate_workspace("dx-changed-cargo-lock-");
    let workspace = scratch.path();
    let lock = Ecosystem::Cargo.lockfile();
    assert_eq!(lock_change(workspace, lock, &[]), strings(&["//:lock"]));
    assert_eq!(
        lock_change(workspace, lock, &["rules_rs++crate+crates"]),
        strings(&["//:lock", "//a:lib", "//a:t", "//b:lib",])
    );
}

#[test]
fn root_module_files_select_the_rules_that_read_them() {
    let scratch = crate_workspace("dx-changed-root-module-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        &format!("{}include(\"//deps:rust.MODULE.bazel\")\n", crate_module()),
    )
    .unwrap();
    write(workspace, "MODULE.bazel.lock", "{}\n").unwrap();
    write(workspace, "deps/BUILD.bazel", "").unwrap();
    write(workspace, "deps/rust.MODULE.bazel", "\n").unwrap();
    for (changed, owner) in [
        ("MODULE.bazel", "//a:module_test"),
        ("MODULE.bazel.lock", "//a:lock_test"),
        ("deps/rust.MODULE.bazel", "//a:segment_test"),
    ] {
        let query = FakeQuery::new(vec![graph(&[
            ("//:module", &["//:MODULE.bazel"]),
            ("//a:module_test", &["//:module"]),
            ("//a:lock_test", &["//:MODULE.bazel.lock"]),
            ("//a:segment_test", &["//deps:rust.MODULE.bazel"]),
            ("//b:lib", &["//b:lib.rs"]),
        ])]);
        let selection = resolve_affected(
            &[change(changed, dx_adopt::ChangeKind::Modified)],
            &BTreeSet::new(),
            workspace,
            &query,
            &[],
            &[],
            None,
        )
        .expect("module file resolves");
        let graph = selection.graph.as_ref().expect("graph");
        let mut selected = graph.affected(&selection.targets);
        selected.retain(|label| label.ends_with("_test"));
        assert_eq!(selected, strings(&[owner]), "{changed}");
        assert!(
            selection.widened.is_empty(),
            "{changed}: {:?}",
            selection.widened
        );
    }
}

#[test]
fn crate_annotation_patches_are_ordinary_owned_files() {
    let scratch = crate_workspace("dx-changed-crate-annotation-");
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"demo\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.annotation(crate = \"serde\", patches = [\"//b:serde.patch\"])\n",
    ).unwrap();
    write(workspace, "b/serde.patch", "x\n").unwrap();
    assert_eq!(
        lock_change(workspace, "b/serde.patch", &[]),
        Vec::<String>::new()
    );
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
            &BTreeSet::new(),
            workspace,
            &query,
            &[],
            &[],
            None,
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

fn crate_module() -> String {
    format!(
        "bazel_dep(name = \"rules_rs\", version = \"1.0\")\ncrate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(\n    cargo_lock = \"//:{}\",\n    cargo_toml = \"//:Cargo.toml\",\n)\n",
        Ecosystem::Cargo.lockfile()
    )
}

fn cargo_lock(serde: &str) -> String {
    format!(
        "version = 3\n\n[[package]]\nname = \"serde\"\nversion = \"{serde}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
    )
}

#[test]
fn included_segment_crate_hubs_count_as_lock_inputs() {
    let scratch = dx_test_scratch::tempdir("dx-changed-segment-hubs-");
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
    let scratch = dx_test_scratch::tempdir("dx-changed-segment-binding-");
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

fn crate_workspace(prefix: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(prefix);
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", &crate_module()).unwrap();
    write(workspace, "BUILD.bazel", "").unwrap();
    write(workspace, "a/BUILD.bazel", "").unwrap();
    write(workspace, "b/BUILD.bazel", "").unwrap();
    write(workspace, Ecosystem::Cargo.lockfile(), &cargo_lock("1.0.2")).unwrap();
    scratch
}

fn crate_graph() -> QueryResult {
    graph(&[
        ("//:lock", &[&format!("//:{}", Ecosystem::Cargo.lockfile())]),
        ("//a:lib", &["@@rules_rs++crate+crates//serde:serde"]),
        ("//a:t", &["//a:lib"]),
        (
            "//b:lib",
            &["@@rules_rs++crate+crates//itoa:itoa", "//b:b.rs"],
        ),
    ])
}

#[test]
fn a_changed_repo_selects_users_that_name_it_by_its_apparent_name() {
    let scratch = dx_test_scratch::tempdir("dx-changed-apparent-repo-");
    let query = FakeQuery::new(vec![graph_with_kinds(&[
        (
            "//web:app",
            "js_binary",
            &["@aspect_rules_js//js/private:launcher.sh"],
        ),
        ("//web:app_test", "sh_test", &["//web:app"]),
        ("//other:z_test", "sh_test", &["@zlib//:z"]),
    ])]);
    let base = Baseline {
        module: ModuleState {
            mapping: BTreeMap::from([
                ("aspect_rules_js".to_owned(), "aspect_rules_js+".to_owned()),
                ("zlib".to_owned(), "zlib+".to_owned()),
            ]),
            ..ModuleState::default()
        },
        ..Baseline::default()
    };
    let selection = resolve_affected(
        &[],
        &BTreeSet::from(["aspect_rules_js+".to_owned()]),
        scratch.path(),
        &query,
        &[],
        &[],
        Some(&base),
    )
    .expect("changed repo resolves");
    let graph = selection.graph.as_ref().expect("graph");
    assert_eq!(
        graph.affected(&selection.targets),
        strings(&["//web:app", "//web:app_test"])
    );
}

#[test]
fn a_changed_repo_selects_rules_whose_rule_class_it_defines() {
    let scratch = dx_test_scratch::tempdir("dx-changed-rule-class-repo-");
    let store = serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": "//:store",
            "ruleClass": "npm_package_store_internal",
            "ruleClassKey": "@@aspect_rules_js+//npm/private:npm_package_store_internal.bzl%npm_package_store_internal",
            "ruleInput": ["//:package.json"],
        }
    })
    .to_string();
    let rules = [
        store,
        graph_rule_of_kind("//web:store_test", "sh_test", &["//:store"], &[]),
        graph_rule_of_kind("//other:z_test", "sh_test", &["//:other.txt"], &[]),
    ];
    let query = FakeQuery::new(vec![FakeQuery::graph(&rules)]);
    let selection = resolve_affected(
        &[],
        &BTreeSet::from(["aspect_rules_js+".to_owned()]),
        scratch.path(),
        &query,
        &[],
        &[],
        None,
    )
    .expect("changed repo resolves");
    let graph = selection.graph.as_ref().expect("graph");
    assert_eq!(
        graph.affected(&selection.targets),
        strings(&["//:store", "//web:store_test"])
    );
}

#[test]
fn a_changed_repo_selects_users_that_reach_it_through_other_external_repos() {
    let scratch = dx_test_scratch::tempdir("dx-changed-chained-repo-");
    let query = FakeQuery::new(vec![graph_with_kinds(&[
        (
            "//web:typecheck_test",
            "ts_test",
            &["@@aspect_rules_js++npm+npm_typescript//:tsc"],
        ),
        (
            "@@aspect_rules_js++npm+npm_typescript//:tsc",
            "js_binary",
            &["@@aspect_rules_js++npm+npm_typescript//:tsc_worker"],
        ),
        (
            "@@aspect_rules_js++npm+npm_typescript//:tsc_worker",
            "js_binary",
            &["@@aspect_rules_js+//js/private:js_binary.cjs.tpl"],
        ),
        ("//other:z_test", "sh_test", &["@@zlib+//:z"]),
    ])]);
    let selection = resolve_affected(
        &[],
        &BTreeSet::from(["aspect_rules_js+".to_owned()]),
        scratch.path(),
        &query,
        &[],
        &[],
        None,
    )
    .expect("changed repo resolves");
    let graph = selection.graph.as_ref().expect("graph");
    assert_eq!(
        graph.affected(&selection.targets),
        strings(&["//web:typecheck_test"])
    );
}

#[test]
fn watched_lock_files_are_the_main_repo_file_values_of_a_valid_lock() {
    let scratch = dx_test_scratch::tempdir("dx-changed-watched-lock-");
    let workspace = scratch.path();
    let lock = r#"{
  "lockFileVersion": 24,
  "FILE:@@//ignored:key": true,
  "moduleExtensions": {
    "//ext:a.bzl%a": {
      "general": {
        "recordedInputs": ["FILE:@@//deps:versions.json 3f2a", "FILE:@//:top.txt", "FILE:@@other//:x.txt"],
        "envVariables": {"FOO": null},
        "sizes": [1, -2, 3.5, false],
        "escaped": "FILE:@@//esc:a\u002eb 00"
      }
    }
  }
}
"#;
    write(workspace, "MODULE.bazel.lock", lock).unwrap();
    let mut watched = watched_lock_files(workspace);
    watched.sort();
    assert_eq!(watched, strings(&["deps/versions.json", "esc/a.b", "top.txt"]));
    write(workspace, "MODULE.bazel.lock", &format!("{lock}trailing")).unwrap();
    assert_eq!(watched_lock_files(workspace), Vec::<String>::new());
    write(workspace, "MODULE.bazel.lock", lock.trim_end().trim_end_matches('}')).unwrap();
    assert_eq!(watched_lock_files(workspace), Vec::<String>::new());
}

fn watching_lock(file: &str) -> String {
    format!(
        r#"{{"lockFileVersion": 24, "moduleExtensions": {{"//ext:a.bzl%a": {{"general": {{"recordedInputs": ["FILE:@@//deps:{file} 00"]}}}}}}}}"#
    )
}

#[test]
fn module_input_cache_reads_once_and_again_after_a_lock_rewrite() {
    let scratch = dx_test_scratch::tempdir("dx-changed-module-cache-");
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", "module(name = \"x\")\n").unwrap();
    write(workspace, "MODULE.bazel.lock", &watching_lock("a.json")).unwrap();
    let cache = ModuleInputCache::new(workspace);
    let first = cache.current();
    assert!(first.contains("deps/a.json"));
    assert!(Rc::ptr_eq(&first, &cache.current()), "an unchanged lock is not read again");
    // Bazel may rewrite the lock between two steps of one run; the longer
    // name changes the size, so the rewrite shows on any mtime granularity.
    write(workspace, "MODULE.bazel.lock", &watching_lock("rewritten.json")).unwrap();
    let after = cache.current();
    assert!(after.contains("deps/rewritten.json"));
    assert!(!after.contains("deps/a.json"));
}

#[test]
fn module_input_cache_sees_a_same_size_lock_rewrite_with_the_old_mtime() {
    let scratch = dx_test_scratch::tempdir("dx-changed-module-cache-");
    let workspace = scratch.path();
    let lock_path = workspace.join("MODULE.bazel.lock");
    write(workspace, "MODULE.bazel", "module(name = \"x\")\n").unwrap();
    write(workspace, "MODULE.bazel.lock", &watching_lock("a.json")).unwrap();
    let before = std::fs::metadata(&lock_path).unwrap();
    let modified = before.modified().unwrap();
    let cache = ModuleInputCache::new(workspace);
    assert!(cache.current().contains("deps/a.json"));
    write(workspace, "MODULE.bazel.lock", &watching_lock("b.json")).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&lock_path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let meta = std::fs::metadata(&lock_path).unwrap();
    assert_eq!(meta.len(), before.len());
    assert_eq!(meta.modified().unwrap(), modified);
    let after = cache.current();
    assert!(after.contains("deps/b.json"));
    assert!(!after.contains("deps/a.json"));
}
