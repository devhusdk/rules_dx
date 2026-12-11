use super::affected::resolve_affected;
use super::tests_support::{
    EVERY_GO_DEPS_USER, GAZELLE, GO_MODULE, RULES_GO, RULES_RS, change, graph_with_kinds,
};
use super::types::WidenedScope;
use crate::resolve::FakeQuery;
use dx_adopt::dependency_sets::Ecosystem;
use dx_test_scratch::write;
use dx_testing::cli::strings;

use super::tests_lock_inputs::base;
use super::tests_module_edits::{go_graph, module_edit, registry_edit, write_registry};

#[test]
fn dev_go_deps_usage_selects_every_go_deps_user() {
    let head = format!(
        "{GO_MODULE}dev = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\", dev_dependency = True)\n\
dev.module(path = \"github.com/rhysd/actionlint\", sum = \"h1:a\", version = \"v1.7.13\")\n\
use_repo(dev, \"com_github_rhysd_actionlint\")\n"
    );
    let (selection, _) = module_edit("dx-changed-dev-go-deps-", &head);
    assert_eq!(selection.targets, strings(&EVERY_GO_DEPS_USER));
    assert_eq!(
        selection.widened,
        [WidenedScope {
            scope:
                "rdeps(//..., @@gazelle++go_deps+*, @@gazelle++go_deps+com_github_rhysd_actionlint)"
                    .to_owned(),
            reason: "changed modules in MODULE.bazel".to_owned(),
            repos: strings(&[
                "@@gazelle++go_deps+*",
                "@@gazelle++go_deps+com_github_rhysd_actionlint"
            ]),
        }]
    );
}

#[test]
fn go_sdk_edit_widens_because_rules_go_registers_its_toolchains() {
    let base = format!(
        "{GO_MODULE}bazel_dep(name = \"rules_go\", version = \"1.0\")\n\
go_sdk = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\")\n\
go_sdk.download(version = \"1.25.0\")\n"
    );
    let head = base.replace("1.25.0", "1.26.0");
    let (selection, _) = registry_edit("dx-changed-go-sdk-", &base, &head, &[GAZELLE, RULES_GO]);
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "module rules_go registers toolchains from @@rules_go++go_sdk+*"
    );
    let deps_base = format!("{GO_MODULE}bazel_dep(name = \"rules_go\", version = \"1.0\")\n");
    let deps_head = format!(
        "{deps_base}go_deps.module(path = \"github.com/x/y\", sum = \"h1:a\", version = \"v1.1.0\")\n"
    );
    let (deps_selection, _) = registry_edit(
        "dx-changed-go-deps-rules-go-",
        &deps_base,
        &deps_head,
        &[GAZELLE, RULES_GO],
    );
    assert_eq!(deps_selection.targets, strings(&["//..."]));
    assert_eq!(
        deps_selection.widened[0].reason,
        "module rules_go also uses @@gazelle++go_deps+*"
    );
}

#[test]
fn repo_passed_to_another_tag_widens() {
    let base = format!(
        "{GO_MODULE}bazel_dep(name = \"rules_rs\", version = \"1.0\")\n\
http_file = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:http.bzl\", \"http_file\")\n\
http_file(name = \"protoc_bin\", sha256 = \"a\", urls = [\"https://example.com/protoc\"])\n\
http_file(name = \"plain_bin\", sha256 = \"a\", urls = [\"https://example.com/plain\"])\n\
crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\n\
crate.annotation(crate = \"prost-build\", build_script_data = [\"@protoc_bin//file\"])\n"
    );
    let head = base.replace(
        "name = \"protoc_bin\", sha256 = \"a\"",
        "name = \"protoc_bin\", sha256 = \"b\"",
    );
    let (selection, _) = registry_edit(
        "dx-changed-passed-repo-",
        &base,
        &head,
        &[GAZELLE, RULES_RS],
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "MODULE.bazel call names @protoc_bin"
    );
    let through_variable = |text: &str| {
        text.replace(
            "build_script_data = [\"@protoc_bin//file\"]",
            "build_script_data = [PROTOC]",
        )
        .replace(
            "crate.annotation(",
            "PROTOC = \"@protoc_bin//file\"\ncrate.annotation(",
        )
    };
    let (var_selection, _) = registry_edit(
        "dx-changed-passed-var-",
        &through_variable(&base),
        &through_variable(&head),
        &[GAZELLE, RULES_RS],
    );
    assert_eq!(var_selection.targets, strings(&["//..."]));
    assert_eq!(
        var_selection.widened[0].reason,
        "MODULE.bazel call names @protoc_bin"
    );
    let plain_head = base.replace(
        "name = \"plain_bin\", sha256 = \"a\"",
        "name = \"plain_bin\", sha256 = \"b\"",
    );
    let (plain_selection, _) = registry_edit(
        "dx-changed-plain-repo-",
        &base,
        &plain_head,
        &[GAZELLE, RULES_RS],
    );
    assert_eq!(plain_selection.targets, Vec::<String>::new());
}

#[test]
fn python_toolchain_edit_widens_and_pip_edit_narrows() {
    let rules_python = (
        "rules_python",
        "module(name = \"rules_python\")\n\
python = use_extension(\"//python/extensions:python.bzl\", \"python\")\n\
use_repo(python, \"pythons_hub\")\n\
register_toolchains(\"@pythons_hub//:all\")\n\
pyrefly = use_extension(\"//python/private:pyrefly.bzl\", \"pyrefly\", dev_dependency = True)\n\
use_repo(pyrefly, \"pyrefly_toolchains\")\n\
register_toolchains(\"@pyrefly_toolchains//:all\", dev_dependency = True)\n",
    );
    let base = format!(
        "{GO_MODULE}bazel_dep(name = \"rules_python\", version = \"1.0\")\n\
python = use_extension(\"@rules_python//python/extensions:python.bzl\", \"python\")\n\
python.toolchain(python_version = \"3.13\")\n\
pip = use_extension(\"@rules_python//python/extensions:pip.bzl\", \"pip\")\n\
pip.parse(hub_name = \"pypi\", python_version = \"3.13\")\n\
use_repo(pip, \"pypi\")\n"
    );
    let head = base.replace(
        "python.toolchain(python_version = \"3.13\")",
        "python.toolchain(python_version = \"3.14\")",
    );
    let (selection, _) =
        registry_edit("dx-changed-python-", &base, &head, &[GAZELLE, rules_python]);
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "module rules_python registers toolchains from @@rules_python++python+*"
    );
    let pip_head = base.replace(
        "pip.parse(hub_name = \"pypi\", python_version = \"3.13\")",
        "pip.parse(hub_name = \"pypi\", python_version = \"3.14\")",
    );
    let (pip_selection, _) = registry_edit(
        "dx-changed-pip-",
        &base,
        &pip_head,
        &[GAZELLE, rules_python],
    );
    assert!(
        pip_selection.targets.is_empty(),
        "{:?}",
        pip_selection.targets
    );
    assert_eq!(
        pip_selection
            .widened
            .last()
            .map(|entry| entry.scope.clone()),
        Some("rdeps(//..., @@rules_python++pip+*)".to_owned())
    );
}

#[test]
fn extension_of_a_module_outside_the_registry_widens() {
    let (selection, _) = registry_edit(
        "dx-changed-go-unregistered-",
        GO_MODULE,
        &format!(
            "{GO_MODULE}go_deps.module(path = \"github.com/x/y\", sum = \"h1:a\", version = \"v1.1.0\")\n"
        ),
        &[],
    );
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "changed @@gazelle++go_deps+* belongs to module gazelle, which has no registry MODULE.bazel"
    );
}

#[test]
fn go_deps_tags_select_every_go_deps_user() {
    for tag in [
        "go_deps.module(path = \"github.com/x/y\", sum = \"h1:a\", version = \"v1.1.0\")\n",
        "go_deps.module(path = \"github.com/fatih/color\", indirect = True, sum = \"h1:b\", version = \"v1.19.0\")\n",
        "go_deps.gazelle_default_attributes(directives = [\"gazelle:proto disable\"])\n",
    ] {
        let (selection, _) = module_edit("dx-changed-go-tag-", &format!("{GO_MODULE}{tag}"));
        assert_eq!(selection.targets, strings(&EVERY_GO_DEPS_USER), "{tag}");
    }
}

#[test]
fn go_sum_update_selects_every_go_deps_user() {
    let scratch = dx_test_scratch::scratch("dx-changed-go-sum-").unwrap();
    let workspace = scratch.path();
    write(workspace, "MODULE.bazel", GO_MODULE).unwrap();
    write_registry(workspace, &[GAZELLE]);
    write(
        workspace,
        "go.mod",
        "module m\n\nrequire github.com/x/y v1.0.0\n",
    )
    .unwrap();
    let sum = "github.com/x/y v1.0.0 h1:a\n";
    write(
        workspace,
        Ecosystem::Go.lockfile(),
        &sum.replace("h1:a", "h1:b"),
    )
    .unwrap();
    let query = FakeQuery::new(vec![FakeQuery::ok(sum), go_graph()]);
    let selection = resolve_affected(
        &[change(
            Ecosystem::Go.lockfile(),
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("go.sum narrows");
    assert_eq!(selection.targets, strings(&EVERY_GO_DEPS_USER));
    assert_eq!(
        selection.widened,
        [WidenedScope {
            scope: "rdeps(//..., @@*+go_deps+*)".to_owned(),
            reason: format!("changed Go modules in {}", Ecosystem::Go.lockfile()),
            repos: strings(&["@@*+go_deps+*"]),
        }]
    );
}

#[test]
fn go_sum_update_widens_when_another_module_uses_go_deps() {
    let scratch = dx_test_scratch::scratch("dx-changed-go-sum-shared-").unwrap();
    let workspace = scratch.path();
    write(
        workspace,
        "MODULE.bazel",
        &format!("{GO_MODULE}bazel_dep(name = \"rules_go\", version = \"1.0\")\n"),
    )
    .unwrap();
    write_registry(workspace, &[GAZELLE, RULES_GO]);
    write(
        workspace,
        "go.mod",
        "module m\n\nrequire google.golang.org/protobuf v1.36.0\n",
    )
    .unwrap();
    let sum = "google.golang.org/protobuf v1.36.0 h1:a\n";
    write(
        workspace,
        Ecosystem::Go.lockfile(),
        &sum.replace("v1.36.0 h1:a", "v1.36.1 h1:b"),
    )
    .unwrap();
    let query = FakeQuery::new(vec![
        FakeQuery::ok(sum),
        graph_with_kinds(&[(
            "//proto:foo_go_proto",
            "go_proto_library",
            &["@@rules_go+//proto:go_proto"],
        )]),
    ]);
    let selection = resolve_affected(
        &[change(
            Ecosystem::Go.lockfile(),
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("go.sum widens");
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "module rules_go also uses @@gazelle++go_deps+*"
    );
}

#[test]
fn root_extension_tag_edit_selects_that_extensions_users() {
    let head = GO_MODULE.replace("version = \"1\")", "version = \"2\")");
    let (selection, _) = module_edit("dx-changed-root-ext-", &head);
    assert_eq!(selection.targets, strings(&["@@+tools+lint//:bin"]));
}

#[test]
fn register_toolchains_edit_still_widens() {
    let head = GO_MODULE.replace("//tc:all", "//tc:other");
    let (selection, calls) = module_edit("dx-changed-register-", &head);
    assert_eq!(selection.targets, strings(&["//..."]));
    assert_eq!(
        selection.widened[0].reason,
        "MODULE.bazel changes register_toolchains"
    );
    assert_eq!(calls, 1);
}

#[test]
fn files_named_by_known_extension_tags_select_its_users() {
    let scratch = dx_test_scratch::scratch("dx-changed-tag-file-").unwrap();
    let workspace = scratch.path();
    let module = GO_MODULE.replace(
        "tools.pin(name = \"lint\", version = \"1\")",
        "tools.pin(name = \"lint\", config = \"//tools:lint.json\")",
    );
    write(workspace, "MODULE.bazel", &module).unwrap();
    write(workspace, "tools/lint.json", "{}\n").unwrap();
    let query = FakeQuery::new(vec![go_graph()]);
    let selection = resolve_affected(
        &[change("tools/lint.json", dx_adopt::ChangeKind::Modified)],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("tag file narrows");
    assert_eq!(selection.targets, strings(&["@@+tools+lint//:bin"]));
}

#[test]
fn included_segment_edit_diffs_like_the_root_module() {
    let scratch = dx_test_scratch::scratch("dx-changed-include-").unwrap();
    let workspace = scratch.path();
    let segment = "tools = use_extension(\"//tools:extensions.bzl\", \"tools\")\ntools.pin(name = \"lint\", version = \"1\")\nuse_repo(tools, \"lint\")\n";
    write(
        workspace,
        "MODULE.bazel",
        "module(name = \"root\")\ninclude(\"//deps:tools.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        workspace,
        "deps/tools.MODULE.bazel",
        &segment.replace("\"1\"", "\"2\""),
    )
    .unwrap();
    let query = FakeQuery::new(vec![FakeQuery::ok(segment), go_graph()]);
    let selection = resolve_affected(
        &[change(
            "deps/tools.MODULE.bazel",
            dx_adopt::ChangeKind::Modified,
        )],
        workspace,
        &query,
        &[],
        &[],
        Some(base()),
    )
    .expect("segment narrows");
    assert_eq!(selection.targets, strings(&["@@+tools+lint//:bin"]));
    assert_eq!(
        query.calls()[0].0,
        strings(&["git", "show", "base:./deps/tools.MODULE.bazel"])
    );
}
