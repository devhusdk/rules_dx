use crate::resolve::{FakeQuery, QueryResult};
use dx_adopt::dependency_sets::Ecosystem;

pub(super) const ROOT_BUILD: &str = "package(default_visibility = [\"//visibility:public\"])\n\
filegroup(name = \"a\", srcs = [\"a.txt\"])\n\
filegroup(name = \"b\", srcs = [\"b.txt\"])\n";

pub(super) const RULES_RS: (&str, &str) = ("rules_rs", "module(name = \"rules_rs\")\n");

pub(super) const LEAF_1_0: &str = "https://bcr.bazel.build/modules/leaf/1.0/MODULE.bazel";

pub(super) const UPDATE: Update = Update {
    leaf: "leaf",
    leaf_extra: "",
    user_extra: "",
    other_extra: "",
    root_extra: "",
    lock_extra: serde_json::Value::Null,
};

pub(super) const GO_MODULE: &str = "module(name = \"root\")\n\
bazel_dep(name = \"gazelle\", version = \"0.54.0\")\n\
go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
go_deps.from_file(go_mod = \"//:go.mod\")\n\
use_repo(go_deps, \"com_github_x_y\")\n\
tools = use_extension(\"//tools:extensions.bzl\", \"tools\")\n\
tools.pin(name = \"lint\", version = \"1\")\n\
use_repo(tools, \"lint\")\n\
register_toolchains(\"//tc:all\")\n";

pub(super) const GAZELLE: (&str, &str) = ("gazelle", "module(name = \"gazelle\")\n");

pub(super) const EVERY_GO_DEPS_USER: [&str; 2] = [
    "@@gazelle++go_deps+com_github_rhysd_actionlint//cmd/actionlint:actionlint",
    "@@gazelle++go_deps+com_github_x_y//:y",
];

pub(super) const RULES_GO: (&str, &str) = (
    "rules_go",
    "module(name = \"rules_go\")\n\
bazel_dep(name = \"gazelle\", version = \"1.0\")\n\
go_sdk = use_extension(\"//go:extensions.bzl\", \"go_sdk\")\n\
use_repo(go_sdk, \"go_toolchains\")\n\
register_toolchains(\"@go_toolchains//:all\")\n\
go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
use_repo(go_deps, \"org_golang_google_protobuf\")\n",
);

pub(super) struct Update {
    pub(super) leaf: &'static str,
    pub(super) leaf_extra: &'static str,
    pub(super) lock_extra: serde_json::Value,
    pub(super) other_extra: &'static str,
    pub(super) root_extra: &'static str,
    pub(super) user_extra: &'static str,
}

pub(super) struct EditWorkspace {
    pub(super) base_lock: String,
    pub(super) base_module: String,
    pub(super) scratch: dx_test_scratch::TempDir,
}

pub(super) fn manifest_of(ecosystem: Ecosystem) -> &'static str {
    ecosystem.manifest_name()
}

pub(super) fn hub_label(ecosystem: &str, rest: &str) -> String {
    let hub = dx_families::hub(ecosystem).unwrap_or_else(|| panic!("setup.hubs entry {ecosystem}"));
    format!("@{}{rest}", hub.hub)
}

pub(super) fn graph(rules: &[(&str, &[&str])]) -> QueryResult {
    let lines: Vec<String> = rules
        .iter()
        .map(|entry| {
            let (name, inputs) = (&entry.0, &entry.1);
            serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleInput": inputs}})
                .to_string()
        })
        .collect();
    FakeQuery::ok(&lines.join("\n"))
}

pub(super) fn graph_with_kinds(rules: &[(&str, &str, &[&str])]) -> QueryResult {
    let lines: Vec<String> = rules
        .iter()
        .map(|entry| { let (name, class, inputs) = (&entry.0, &entry.1, &entry.2);
            serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleClass": class, "ruleInput": inputs}})
                .to_string()
        })
        .collect();
    FakeQuery::ok(&lines.join("\n"))
}

pub(super) fn change(path: &str, kind: dx_adopt::ChangeKind) -> dx_adopt::GitChange {
    dx_adopt::GitChange {
        path: path.to_owned(),
        from: None,
        kind,
    }
}

pub(super) fn renamed(from: &str, path: &str) -> dx_adopt::GitChange {
    dx_adopt::GitChange {
        path: path.to_owned(),
        from: Some(from.to_owned()),
        kind: dx_adopt::ChangeKind::Renamed,
    }
}
