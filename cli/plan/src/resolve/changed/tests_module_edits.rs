use super::affected::resolve_affected;
use super::tests_support::{
    EditWorkspace, GAZELLE, GO_MODULE, LEAF_1_0, UPDATE, Update, change, graph_with_kinds,
};
use super::types::{AffectedSelection, WidenedScope};
use crate::resolve::{FakeQuery, QueryResult};
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::path::Path;

use super::tests_lock_inputs::base;

pub(super) fn cache_put(workspace: &Path, text: &str) -> String {
    use std::fs;
    let hash = dx_digest::sha256_hex(text.as_bytes());
    let dir = workspace
        .join("cache/content_addressable/sha256")
        .join(&hash);
    fs::create_dir_all(&dir).expect("cache dir");
    fs::write(dir.join("file"), text).expect("cache file");
    hash
}

pub(super) fn edit_workspace(prefix: &str, update: &Update) -> EditWorkspace {
    let scratch = dx_test_scratch::scratch(prefix).unwrap();
    let workspace = scratch.path();
    let leaf = update.leaf;
    let module = |version: &str| {
        format!(
            "module(name = \"root\")\nbazel_dep(name = \"user\", version = \"1.0\")\nbazel_dep(name = \"{leaf}\", version = \"{version}\")\nbazel_dep(name = \"other\", version = \"1.0\")\n{}",
            update.root_extra
        )
    };
    write(workspace, "MODULE.bazel", &module("1.1")).unwrap();
    write(
        workspace,
        ".bazelrc",
        &format!("common --repository_cache={}/cache\n", workspace.display()),
    )
    .unwrap();
    write(
        workspace,
        "d/BUILD.bazel",
        &format!("load(\"@{leaf}//:defs.bzl\", \"x\")\n"),
    )
    .unwrap();
    write(workspace, "e/BUILD.bazel", "").unwrap();
    let leaf_old = cache_put(
        workspace,
        &format!("module(name = \"{leaf}\", version = \"1.0\")\n"),
    );
    let leaf_new = cache_put(
        workspace,
        &format!(
            "module(name = \"{leaf}\", version = \"1.1\")\n{}",
            update.leaf_extra
        ),
    );
    let user = cache_put(
        workspace,
        &format!(
            "module(name = \"user\")\nbazel_dep(name = \"{leaf}\", version = \"1.0\")\n{}",
            update.user_extra
        ),
    );
    let other = cache_put(
        workspace,
        &format!("module(name = \"other\")\n{}", update.other_extra),
    );
    let url = |name: &str, version: &str, file: &str| {
        format!("https://bcr.bazel.build/modules/{name}/{version}/{file}")
    };
    let mut hashes = serde_json::Map::new();
    for (key, value) in [
        (url(leaf, "1.0", "MODULE.bazel"), leaf_old),
        (url("user", "1.0", "MODULE.bazel"), user),
        (url("user", "1.0", "source.json"), "u".to_owned()),
        (url("other", "1.0", "MODULE.bazel"), other),
        (url("other", "1.0", "source.json"), "o".to_owned()),
    ] {
        hashes.extend([(key, value.into())]);
    }
    let mut base_hashes = hashes.clone();
    base_hashes.extend([(url(leaf, "1.0", "source.json"), "s10".into())]);
    hashes.extend([(url(leaf, "1.1", "MODULE.bazel"), leaf_new.into())]);
    hashes.extend([(url(leaf, "1.1", "source.json"), "s11".into())]);
    let lock = |registry_hashes: serde_json::Map<String, serde_json::Value>,
                extra: &serde_json::Value| {
        let mut root =
            serde_json::json!({"lockFileVersion": 24i32, "registryFileHashes": registry_hashes});
        if let (Some(root), Some(extra)) = (root.as_object_mut(), extra.as_object()) {
            root.extend(extra.clone());
        }
        root.to_string()
    };
    write(
        workspace,
        "MODULE.bazel.lock",
        &lock(hashes, &update.lock_extra),
    )
    .unwrap();
    EditWorkspace {
        scratch,
        base_module: module("1.0"),
        base_lock: lock(base_hashes, &serde_json::Value::Null),
    }
}

pub(super) fn update_graph() -> QueryResult {
    graph_with_kinds(&[
        ("//d:lib", "cc_library", &["@@leaf+//:lib"]),
        ("//u:lib", "cc_library", &["@@user+//:lib"]),
        ("//e:lib", "cc_library", &["@@other+//:lib"]),
    ])
}

pub(super) fn resolve_edit(fixture: &EditWorkspace, query: &FakeQuery) -> AffectedSelection {
    resolve_affected(
        &[
            change("MODULE.bazel", dx_adopt::ChangeKind::Modified),
            change("MODULE.bazel.lock", dx_adopt::ChangeKind::Modified),
        ],
        fixture.scratch.path(),
        query,
        &[],
        &[],
        Some(base()),
    )
    .expect("update resolves")
}

pub(super) fn widened_reason(fixture: &EditWorkspace, query: &FakeQuery) -> String {
    let selection = resolve_edit(fixture, query);
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened.len(), 1, "{:?}", selection.widened);
    selection.widened[0].reason.clone()
}

pub(super) fn base_reads(fixture: &EditWorkspace) -> FakeQuery {
    FakeQuery::new(vec![
        FakeQuery::ok(&fixture.base_module),
        FakeQuery::ok(&fixture.base_lock),
    ])
}

#[test]
fn version_only_bazel_dep_update_selects_its_users() {
    let fixture = edit_workspace("dx-changed-update-", &UPDATE);
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&fixture.base_module),
        FakeQuery::ok(&fixture.base_lock),
        update_graph(),
    ]);
    let selection = resolve_edit(&fixture, &query);
    assert_eq!(
        selection.targets,
        strings(&["//d:all", "@@leaf+//:lib", "@@user+//:lib"])
    );
    assert_eq!(
        selection.widened,
        [
            WidenedScope {
                scope: "//d:all".to_owned(),
                reason: "loads @leaf".to_owned(),
                repos: Vec::new(),
            },
            WidenedScope {
                scope: "rdeps(//..., @leaf, @user)".to_owned(),
                reason: "changed modules in MODULE.bazel".to_owned(),
                repos: strings(&["@leaf", "@user"]),
            },
        ]
    );
    let graph = selection.graph.as_ref().expect("graph");
    let seeds = strings(&["@@leaf+//:lib", "@@user+//:lib"]);
    assert_eq!(graph.affected(&seeds), ["//d:lib", "//u:lib"]);
    let calls = query.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, strings(&["git", "show", "base:./MODULE.bazel"]));
    assert_eq!(
        calls[1].0,
        strings(&["git", "show", "base:./MODULE.bazel.lock"])
    );
}

#[test]
fn update_of_toolchain_registering_module_widens() {
    for (update, module) in [
        (
            Update {
                leaf_extra: "register_toolchains(\"//:t\")\n",
                ..UPDATE
            },
            "leaf",
        ),
        (
            Update {
                user_extra: "register_execution_platforms(\"//:p\")\n",
                ..UPDATE
            },
            "user",
        ),
    ] {
        let fixture = edit_workspace("dx-changed-update-tc-", &update);
        let query = base_reads(&fixture);
        assert_eq!(
            widened_reason(&fixture, &query),
            format!("changed module {module} registers toolchains")
        );
        assert_eq!(query.calls().len(), 2);
    }
}

#[test]
fn dev_deps_and_dev_registrations_of_registry_modules_do_not_widen() {
    let fixture = edit_workspace(
        "dx-changed-update-dev-",
        &Update {
            user_extra: "register_toolchains(\"//:t\", dev_dependency = True)\n",
            other_extra: "bazel_dep(name = \"leaf\", version = \"1.0\", dev_dependency = True)\nregister_toolchains(\"//:t\")\n",
            ..UPDATE
        },
    );
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&fixture.base_module),
        FakeQuery::ok(&fixture.base_lock),
        update_graph(),
    ]);
    let selection = resolve_edit(&fixture, &query);
    assert_eq!(
        selection.targets,
        strings(&["//d:all", "@@leaf+//:lib", "@@user+//:lib"])
    );
    let graph = selection.graph.as_ref().expect("graph");
    let seeds = strings(&["@@leaf+//:lib", "@@user+//:lib"]);
    assert_eq!(graph.affected(&seeds), ["//d:lib", "//u:lib"]);
}

#[test]
fn update_of_bazel_tools_dep_widens() {
    let fixture = edit_workspace(
        "dx-changed-update-cc-",
        &Update {
            leaf: "rules_cc",
            ..UPDATE
        },
    );
    let query = base_reads(&fixture);
    assert_eq!(
        widened_reason(&fixture, &query),
        "changed module bazel_tools registers toolchains"
    );
}

#[test]
fn module_call_edit_widens() {
    let fixture = edit_workspace("dx-changed-update-edit-", &UPDATE);
    let edited = fixture.base_module.replace("\"root\"", "\"renamed\"");
    let query = FakeQuery::new(vec![FakeQuery::ok(&edited)]);
    assert_eq!(
        widened_reason(&fixture, &query),
        "MODULE.bazel changes module"
    );
    assert_eq!(query.calls().len(), 1);
}

#[test]
fn bump_next_to_an_unchanged_patched_override_narrows() {
    let fixture = edit_workspace(
        "dx-changed-update-patched-",
        &Update {
            root_extra: "single_version_override(module_name = \"other\", patches = [\"//p:o.patch\"])\n",
            ..UPDATE
        },
    );
    write(
        fixture.scratch.path(),
        "p/o.patch",
        "--- a/MODULE.bazel\n+++ b/MODULE.bazel\n-module(name = \"other\")\n+module(name = \"other\", compatibility_level = 1)\n",
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&fixture.base_module),
        FakeQuery::ok(&fixture.base_lock),
        update_graph(),
    ]);
    let selection = resolve_edit(&fixture, &query);
    assert_eq!(
        selection.targets,
        strings(&["//d:all", "@@leaf+//:lib", "@@user+//:lib"])
    );
}

#[test]
fn module_update_without_lock_update_widens() {
    let fixture = edit_workspace("dx-changed-update-stale-", &UPDATE);
    write(
        fixture.scratch.path(),
        "MODULE.bazel.lock",
        &fixture.base_lock,
    )
    .unwrap();
    let query = FakeQuery::new(vec![FakeQuery::ok(&fixture.base_module)]);
    let selection = resolve_affected(
        &[change("MODULE.bazel", dx_adopt::ChangeKind::Modified)],
        fixture.scratch.path(),
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("update resolves");
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(selection.widened.len(), 1, "{:?}", selection.widened);
    assert_eq!(
        selection.widened[0].reason,
        "workspace input MODULE.bazel.lock"
    );
    assert_eq!(query.calls().len(), 1);
}

#[test]
fn missing_cached_module_file_widens() {
    use std::fs;
    let fixture = edit_workspace("dx-changed-update-miss-", &UPDATE);
    fs::remove_dir_all(fixture.scratch.path().join("cache")).expect("drop cache");
    let query = base_reads(&fixture);
    assert!(widened_reason(&fixture, &query).starts_with("no cached MODULE.bazel for "));
}

pub(super) fn without_cached_leaf_1_0(fixture: &EditWorkspace) -> &'static str {
    use std::fs;
    let text = "module(name = \"leaf\", version = \"1.0\")\n";
    let hash = dx_digest::sha256_hex(text.as_bytes());
    let dir = fixture
        .scratch
        .path()
        .join("cache/content_addressable/sha256")
        .join(hash);
    fs::remove_dir_all(dir).expect("drop leaf 1.0");
    text
}

#[test]
fn base_module_file_missing_from_the_cache_is_fetched_from_its_registry() {
    let fixture = edit_workspace("dx-changed-update-fetch-", &UPDATE);
    let text = without_cached_leaf_1_0(&fixture);
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&fixture.base_module),
        FakeQuery::ok(&fixture.base_lock),
        update_graph(),
    ])
    .serving(LEAF_1_0, text);
    let selection = resolve_edit(&fixture, &query);
    assert_eq!(
        selection.targets,
        strings(&["//d:all", "@@leaf+//:lib", "@@user+//:lib"])
    );
}

#[test]
fn fetched_module_file_with_wrong_hash_widens() {
    let fixture = edit_workspace("dx-changed-update-fetch-hash-", &UPDATE);
    let _: &str = without_cached_leaf_1_0(&fixture);
    let query = base_reads(&fixture).serving(LEAF_1_0, "module(name = \"leaf\")\n");
    assert_eq!(
        widened_reason(&fixture, &query),
        "no cached MODULE.bazel for leaf@1.0"
    );
}

#[test]
fn cache_file_with_wrong_hash_is_ignored() {
    use std::fs;
    let fixture = edit_workspace("dx-changed-update-hash-", &UPDATE);
    let user = "module(name = \"user\")\nbazel_dep(name = \"leaf\", version = \"1.0\")\n";
    let hash = dx_digest::sha256_hex(user.as_bytes());
    let file = fixture
        .scratch
        .path()
        .join("cache/content_addressable/sha256")
        .join(hash)
        .join("file");
    fs::write(file, "module(name = \"user\")\n").expect("tamper");
    let query = base_reads(&fixture);
    assert_eq!(
        widened_reason(&fixture, &query),
        "no cached MODULE.bazel for user@1.0"
    );
}

#[test]
fn lock_extension_change_selects_its_repos() {
    let extra = serde_json::json!({"moduleExtensions": {"@@other+//:e.bzl%e": {"x": 1i32}}});
    let fixture = edit_workspace(
        "dx-changed-update-ext-",
        &Update {
            lock_extra: extra,
            ..UPDATE
        },
    );
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&fixture.base_module),
        FakeQuery::ok(&fixture.base_lock),
        graph_with_kinds(&[
            ("//d:lib", "cc_library", &["@@leaf+//:lib"]),
            ("//e:lib", "cc_library", &["@@other+//:lib"]),
            ("//h:lib", "cc_library", &["@@other++e+hub//:lib"]),
        ]),
    ]);
    let selection = resolve_edit(&fixture, &query);
    assert_eq!(
        selection.targets,
        strings(&["//d:all", "@@leaf+//:lib", "@@other++e+hub//:lib"])
    );
    assert_eq!(
        selection.widened.last().map(|entry| entry.repos.clone()),
        Some(strings(&["@leaf", "@user", "@@other++e+*"]))
    );
}

#[test]
fn lock_extension_change_widens_when_its_module_registers_its_repos() {
    let extra = serde_json::json!({"moduleExtensions": {"@@other+//:e.bzl%e": {"x": 1i32}}});
    let fixture = edit_workspace(
        "dx-changed-update-ext-tc-",
        &Update {
            other_extra: "e = use_extension(\"//:e.bzl\", \"e\")\nuse_repo(e, \"hub\")\nregister_toolchains(\"@hub//:all\")\n",
            lock_extra: extra,
            ..UPDATE
        },
    );
    let query = base_reads(&fixture);
    assert_eq!(
        widened_reason(&fixture, &query),
        "module other registers toolchains from @@other++e+*"
    );
}

#[test]
fn local_path_override_widens() {
    let fixture = edit_workspace(
        "dx-changed-update-local-",
        &Update {
            root_extra: "local_path_override(module_name = \"other\", path = \"o\")\n",
            ..UPDATE
        },
    );
    let query = base_reads(&fixture);
    assert_eq!(
        widened_reason(&fixture, &query),
        "MODULE.bazel local_path_override for other hides its MODULE.bazel"
    );
}

pub(super) fn go_graph() -> QueryResult {
    graph_with_kinds(&[
        (
            "//tools/ci:actionlint_test",
            "sh_test",
            &["@@gazelle++go_deps+com_github_rhysd_actionlint//cmd/actionlint:actionlint"],
        ),
        (
            "//app:lib",
            "go_library",
            &["@@gazelle++go_deps+com_github_x_y//:y"],
        ),
        ("//lint:check", "sh_test", &["@@+tools+lint//:bin"]),
        ("//other:lib", "cc_library", &["@@rules_cc+//:x"]),
    ])
}

pub(super) fn module_edit(prefix: &str, head: &str) -> (AffectedSelection, usize) {
    registry_edit(prefix, GO_MODULE, head, &[GAZELLE])
}

pub(super) fn write_registry(workspace: &Path, registry: &[(&str, &str)]) {
    write(
        workspace,
        ".bazelrc",
        &format!("common --repository_cache={}/cache\n", workspace.display()),
    )
    .unwrap();
    let mut hashes = serde_json::Map::new();
    for entry in registry {
        let (name, text) = (&entry.0, &entry.1);
        hashes.extend([(
            format!("https://bcr.bazel.build/modules/{name}/1.0/MODULE.bazel"),
            cache_put(workspace, text).into(),
        )]);
    }
    write(
        workspace,
        "MODULE.bazel.lock",
        &serde_json::json!({"lockFileVersion": 24i32, "registryFileHashes": hashes}).to_string(),
    )
    .unwrap();
}

pub(super) fn registry_edit(
    prefix: &str,
    before: &str,
    head: &str,
    registry: &[(&str, &str)],
) -> (AffectedSelection, usize) {
    let scratch = dx_test_scratch::scratch(prefix).unwrap();
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", head).unwrap();
    write(
        workspace,
        "go.mod",
        "module m\n\nrequire github.com/x/y v1.0.0\n",
    )
    .unwrap();
    write_registry(workspace, registry);
    let query = FakeQuery::new(vec![FakeQuery::ok(before), go_graph()]);
    let selection = resolve_affected(
        &[change("MODULE.bazel", dx_adopt::ChangeKind::Modified)],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("module edit resolves");
    (selection, query.calls().len())
}
