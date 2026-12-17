use super::baseline::Baseline;
use super::tests_bzl::{bzl_workspace, widened};
use super::tests_support::{change, resolve_affected};
use super::tests_toolchains::toolchain;
use super::types::AffectedSelection;
use crate::resolve::{FakeQuery, QueryResult, RuleDigests, RuleGraph, package_group_digests};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::path::Path;

fn evaluated(name: &str, class: &str, hash: &str, inputs: &[&str]) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": class,
        "ruleInput": inputs,
        "attribute": [
            {"name": "$internal_attr_hash", "type": "STRING", "stringValue": hash},
            {"name": "$rule_implementation_hash", "type": "STRING", "stringValue": "impl"},
        ],
    }})
    .to_string()
}

fn answer(lines: &[String]) -> QueryResult {
    FakeQuery::ok(&lines.join("\n"))
}

fn digests_of(workspace: &Path, lines: &[String]) -> RuleDigests {
    RuleGraph::load(workspace, &FakeQuery::new(vec![answer(lines)]), &[])
        .expect("base graph")
        .rule_digests()
}

fn base_with(mut rules: RuleDigests) -> Baseline {
    let _groups = rules.package_groups.get_or_insert_default();
    Baseline {
        rules: Some(rules),
        ..Baseline::default()
    }
}

fn no_groups() -> QueryResult {
    answer(&[])
}

fn resolve_bzl(workspace: &Path, query: &FakeQuery, base: &Baseline) -> AffectedSelection {
    resolve_affected(
        &[change("tools/defs.bzl", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        query,
        &[],
        &[],
        Some(base),
    )
    .expect("bzl resolves")
}

fn toolchain_workspace(prefix: &str) -> dx_test_scratch::TempDir {
    let scratch = bzl_workspace(prefix);
    write(
        scratch.path(),
        "tc/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    scratch
}

#[test]
fn bzl_change_selects_only_rules_that_evaluate_differently() {
    let scratch = toolchain_workspace("dx-changed-digest-narrow-");
    let workspace = scratch.path();
    let base = digests_of(
        workspace,
        &[
            evaluated("//app:lib", "py_library", "a", &[]),
            evaluated("//app:bin", "py_binary", "b1", &["//app:lib"]),
            evaluated("//tc:linter", "toolchain", "t", &[]),
        ],
    );
    let query = FakeQuery::new(vec![
        answer(&[
            evaluated("//app:lib", "py_library", "a", &[]),
            evaluated("//app:bin", "py_binary", "b2", &["//app:lib"]),
            evaluated("//tc:linter", "toolchain", "t", &[]),
        ]),
        no_groups(),
    ]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(selection.targets, strings(&["//app:bin"]));
    assert_eq!(
        selection.widened,
        widened(&[(
            "//app:bin",
            "evaluates differently after changes to tools/defs.bzl"
        )])
    );
    assert_eq!(query.calls().len(), 2);
}

#[test]
fn rules_outside_the_loading_packages_that_evaluate_differently_are_selected() {
    let scratch = toolchain_workspace("dx-changed-digest-elsewhere-");
    let workspace = scratch.path();
    let base = digests_of(
        workspace,
        &[
            evaluated("//other:kept", "py_library", "k", &[]),
            evaluated("//other:rule", "kt_library", "r1", &[]),
        ],
    );
    let query = FakeQuery::new(vec![
        answer(&[
            evaluated("//other:kept", "py_library", "k", &[]),
            evaluated("//other:rule", "kt_library", "r2", &[]),
        ]),
        no_groups(),
    ]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(selection.targets, strings(&["//other:rule"]));
    assert_eq!(
        selection.widened,
        widened(&[("//other:rule", "evaluates differently")])
    );
}

#[test]
fn external_rules_that_evaluate_differently_are_selected() {
    let scratch = toolchain_workspace("dx-changed-digest-external-");
    let workspace = scratch.path();
    let base = digests_of(
        workspace,
        &[
            evaluated("@@ext+//:runtime", "cc_library", "r1", &[]),
            evaluated("@@ext+//:kept", "cc_library", "k", &[]),
            evaluated("//app:bin", "cc_binary", "b", &["@@ext+//:runtime"]),
        ],
    );
    let query = FakeQuery::new(vec![
        answer(&[
            evaluated("@@ext+//:runtime", "cc_library", "r2", &[]),
            evaluated("@@ext+//:kept", "cc_library", "k", &[]),
            evaluated("@@ext+//:added", "cc_library", "a", &[]),
            evaluated("//app:bin", "cc_binary", "b", &["@@ext+//:runtime"]),
        ]),
        no_groups(),
    ])
    .holding(&["ext+"]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(selection.targets, strings(&["@@ext+//:runtime"]));
    assert_eq!(
        selection.widened,
        widened(&[("@@ext+//:runtime", "evaluates differently")])
    );
}

#[test]
fn a_bzl_that_only_external_repos_load_selects_the_rules_it_changes() {
    let scratch = bzl_workspace("dx-changed-digest-external-only-");
    let workspace = scratch.path();
    write(workspace, "tools/runtime.bzl", "y = 1\n").unwrap();
    let base = digests_of(
        workspace,
        &[evaluated("@@ext+//:runtime", "cc_library", "r1", &[])],
    );
    let query = FakeQuery::new(vec![
        answer(&[evaluated("@@ext+//:runtime", "cc_library", "r2", &[])]),
        no_groups(),
    ]);
    let selection = resolve_affected(
        &[change("tools/runtime.bzl", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        &query,
        &[],
        &[],
        Some(&base_with(base)),
    )
    .expect("bzl resolves");
    assert_eq!(selection.targets, strings(&["@@ext+//:runtime"]));
}

#[test]
fn bzl_change_that_reevaluates_a_toolchain_selects_its_type_users() {
    let scratch = toolchain_workspace("dx-changed-digest-toolchain-");
    let workspace = scratch.path();
    let base = digests_of(
        workspace,
        &[
            evaluated("//tc:linter", "toolchain", "t1", &[]),
            evaluated("//app:lint_test", "sh_test", "l", &[]),
        ],
    );
    let query = FakeQuery::new(vec![
        answer(&[
            evaluated("//tc:linter", "toolchain", "t2", &[]),
            evaluated("//app:lint_test", "sh_test", "l", &[]),
        ]),
        no_groups(),
        FakeQuery::ok(&toolchain("//tc:linter", "//tc:linter_type", "//tc:impl")),
        FakeQuery::ok("//app:lint_test\n"),
    ]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(
        selection.targets,
        strings(&["//app:lint_test", "//tc:linter"])
    );
    assert_eq!(
        selection.widened.last().map(|entry| entry.scope.as_str()),
        Some("rdeps(//..., //tc:linter_type)")
    );
}

#[test]
fn new_unhashed_and_gone_rules_count_as_changed() {
    let scratch = toolchain_workspace("dx-changed-digest-gone-");
    let workspace = scratch.path();
    let base = digests_of(
        workspace,
        &[
            evaluated("//app:kept", "py_library", "k", &[]),
            evaluated("//app:gone", "py_library", "g", &[]),
            evaluated("//app:plain", "py_library", "p", &[]),
        ],
    );
    let unhashed =
        serde_json::json!({"type": "RULE", "rule": {"name": "//app:plain", "ruleClass": "py_library"}})
            .to_string();
    let query = FakeQuery::new(vec![
        answer(&[
            evaluated("//app:kept", "py_library", "k", &[]),
            evaluated("//app:new", "py_library", "n", &[]),
            unhashed,
        ]),
        no_groups(),
    ]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(
        selection.targets,
        strings(&["//app:gone", "//app:new", "//app:plain"])
    );
    assert_eq!(
        selection.widened,
        widened(&[
            ("//app:gone", "is gone after changes to tools/defs.bzl"),
            (
                "//app:new",
                "evaluates differently after changes to tools/defs.bzl"
            ),
            (
                "//app:plain",
                "evaluates differently after changes to tools/defs.bzl"
            ),
        ])
    );
}

#[test]
fn gone_toolchain_selects_everything() {
    let scratch = toolchain_workspace("dx-changed-digest-gone-toolchain-");
    let workspace = scratch.path();
    let base = digests_of(
        workspace,
        &[evaluated("//tc:linter", "toolchain", "t", &[])],
    );
    let query = FakeQuery::new(vec![answer(&[]), no_groups()]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(
        selection
            .widened
            .first()
            .map(|entry| (entry.scope.as_str(), entry.reason.as_str())),
        Some((
            "//...",
            "toolchain //tc:linter is gone after changes to tools/defs.bzl"
        ))
    );
}

#[test]
fn package_features_keep_the_whole_package() {
    let scratch = toolchain_workspace("dx-changed-digest-package-");
    let workspace = scratch.path();
    write(
        workspace,
        "app/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\npackage(\n    default_visibility = [\"//visibility:public\"],\n    features = x,\n)\n",
    )
    .unwrap();
    let lines = [
        evaluated("//app:lib", "py_library", "a", &[]),
        evaluated("//tc:config", "java_package_configuration", "c", &[]),
    ];
    let base = digests_of(workspace, &lines);
    let query = FakeQuery::new(vec![answer(&lines), no_groups()]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "loads tools/defs.bzl")])
    );
}

#[test]
fn baseline_without_package_groups_keeps_whole_packages() {
    let scratch = toolchain_workspace("dx-changed-digest-unknown-groups-");
    let workspace = scratch.path();
    let lines = [
        evaluated("//app:lib", "py_library", "a", &[]),
        evaluated(
            "//tc:config",
            "java_package_configuration",
            "c",
            &["//tc:own"],
        ),
    ];
    let base = Baseline {
        rules: Some(digests_of(workspace, &lines)),
        ..Baseline::default()
    };
    let query = FakeQuery::new(vec![answer(&lines)]);
    let selection = resolve_bzl(workspace, &query, &base);
    assert_eq!(
        selection.targets,
        strings(&["//app:all", "//tc:all", "//tc:own"])
    );
    assert_eq!(query.calls().len(), 1);
}

fn group(name: &str, packages: &[&str]) -> String {
    serde_json::json!({"type": "PACKAGE_GROUP", "packageGroup": {
        "name": name,
        "containedPackage": packages,
    }})
    .to_string()
}

fn grouped_workspace(prefix: &str) -> (dx_test_scratch::TempDir, Vec<String>) {
    let scratch = toolchain_workspace(prefix);
    write(
        scratch.path(),
        "tc/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\npackage_group(name = \"own\", packages = x)\n",
    )
    .unwrap();
    let lines = vec![
        evaluated(
            "//tc:config",
            "java_package_configuration",
            "c",
            &["//tc:own"],
        ),
        evaluated("//other:uses", "java_library", "u", &["//tc:config"]),
    ];
    (scratch, lines)
}

fn grouped_base(workspace: &Path, lines: &[String], groups: &[String]) -> Baseline {
    let mut rules = digests_of(workspace, lines);
    rules.package_groups = Some(
        package_group_digests(workspace, &FakeQuery::new(vec![answer(groups)]), &[])
            .expect("base groups"),
    );
    write(workspace, "tools/defs.bzl", "x = 2\n").unwrap();
    base_with(rules)
}

#[test]
fn package_groups_in_the_baseline_are_compared_per_group() {
    let (scratch, lines) = grouped_workspace("dx-changed-digest-groups-");
    let workspace = scratch.path();
    let base = grouped_base(
        workspace,
        &lines,
        &[
            group("//tc:own", &["//a/..."]),
            group("//tc:old", &["//b/..."]),
        ],
    );
    let query = FakeQuery::new(vec![
        answer(&lines),
        answer(&[group("//tc:own", &["//c/..."])]),
    ]);
    let selection = resolve_bzl(workspace, &query, &base);
    assert_eq!(selection.targets, strings(&["//tc:old", "//tc:own"]));
    assert_eq!(
        selection.widened,
        widened(&[
            (
                "//tc:old",
                "package group differs after changes to tools/defs.bzl"
            ),
            (
                "//tc:own",
                "package group differs after changes to tools/defs.bzl"
            ),
        ])
    );
}

#[test]
fn unchanged_package_groups_select_nothing() {
    let (scratch, lines) = grouped_workspace("dx-changed-digest-same-groups-");
    let workspace = scratch.path();
    let groups = [group("//tc:own", &["//a/...", "//b/..."])];
    let base = grouped_base(workspace, &lines, &groups);
    let query = FakeQuery::new(vec![
        answer(&lines),
        answer(&[group("//tc:own", &["//b/...", "//a/..."])]),
    ]);
    let selection = resolve_bzl(workspace, &query, &base);
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::new());
}

#[test]
fn package_groups_that_cannot_be_listed_select_everything() {
    let (scratch, lines) = grouped_workspace("dx-changed-digest-failed-groups-");
    let workspace = scratch.path();
    let base = grouped_base(workspace, &lines, &[group("//tc:own", &["//a/..."])]);
    let query = FakeQuery::new(vec![answer(&lines), FakeQuery::failed("ERROR: boom\n")]);
    let selection = resolve_bzl(workspace, &query, &base);
    assert!(
        selection.widened.iter().any(|entry| entry.scope == "//..."
            && entry.reason.starts_with("cannot list package groups: "))
    );
}

#[test]
fn plain_package_call_is_compared_per_rule() {
    let scratch = toolchain_workspace("dx-changed-digest-plain-package-");
    let workspace = scratch.path();
    write(
        workspace,
        "app/BUILD.bazel",
        "load(\"//tools:defs.bzl\", \"x\")\npackage(default_visibility = [\"//visibility:public\"])\nmy_package(name = \"c\", features = [\"x\"])\n",
    )
    .unwrap();
    let lines = [evaluated("//app:lib", "py_library", "a", &[])];
    let base = digests_of(workspace, &lines);
    let query = FakeQuery::new(vec![answer(&lines), no_groups()]);
    let selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::new());
}

#[test]
fn rule_digests_round_trip_through_the_baseline() {
    let scratch = toolchain_workspace("dx-changed-digest-baseline-");
    let rules = digests_of(
        scratch.path(),
        &[
            evaluated("//tc:linter", "toolchain", "t", &[]),
            evaluated("@@ext+//:lib", "py_library", "e", &[]),
        ],
    );
    assert_eq!(
        rules.digests.keys().collect::<Vec<_>>(),
        ["//tc:linter", "@@ext+//:lib"]
    );
    assert_eq!(rules.toolchains.iter().collect::<Vec<_>>(), ["//tc:linter"]);
    let base = base_with(rules);
    assert_eq!(Baseline::decode(&base.encode()).expect("decodes"), base);
}

fn suite_named_all(suite: &str) -> Vec<String> {
    vec![
        evaluated("//app:lib", "py_library", "a", &[]),
        evaluated("//app:lib_test", "py_test", "t", &["//app:lib"]),
        evaluated("//app:all", "test_suite", suite, &["//app:lib_test"]),
        evaluated("//other:bin", "py_binary", "b", &["//app:lib"]),
    ]
}

#[test]
fn a_rule_named_all_that_evaluates_differently_stays_that_rule() {
    let scratch = toolchain_workspace("dx-changed-digest-named-all-");
    let workspace = scratch.path();
    let base = digests_of(workspace, &suite_named_all("s1"));
    let query = FakeQuery::new(vec![answer(&suite_named_all("s2")), no_groups()]);
    let mut selection = resolve_bzl(workspace, &query, &base_with(base));
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(selection.exact, BTreeSet::from(["//app:all".to_owned()]));
    let graph = selection.graph.take().expect("graph");
    assert_eq!(graph.affected(selection.scopes()), strings(&["//app:all"]));
    assert_eq!(
        graph.affected_tests(selection.scopes(), &graph.affected(selection.scopes())),
        strings(&["//app:lib_test"])
    );
    assert_eq!(
        graph.affected(&selection.targets),
        strings(&["//app:all", "//app:lib", "//app:lib_test", "//other:bin"])
    );
}

#[test]
fn a_package_widening_spelled_like_a_changed_rule_keeps_the_whole_package() {
    let scratch = toolchain_workspace("dx-changed-digest-named-all-package-");
    let workspace = scratch.path();
    let base = digests_of(workspace, &suite_named_all("s1"));
    let query = FakeQuery::new(vec![answer(&suite_named_all("s2")), no_groups()]);
    let mut selection = resolve_affected(
        &[
            change("tools/defs.bzl", dx_adopt::ChangeKind::Modified),
            change("app/BUILD.bazel", dx_adopt::ChangeKind::Modified),
        ],
        &BTreeSet::new(),
        workspace,
        &query,
        &[],
        &[],
        Some(&base_with(base)),
    )
    .expect("resolves");
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert!(selection.exact.is_empty(), "{:?}", selection.exact);
    let graph = selection.graph.take().expect("graph");
    assert_eq!(
        graph.affected(selection.scopes()),
        strings(&["//app:all", "//app:lib", "//app:lib_test", "//other:bin"])
    );
}

const LISTED: &str =
    "load(\"//tools:defs.bzl\", \"lib\")\n\nlib(name = \"lib\")\n\nlib(name = \"old\")\n";

fn producing(name: &str, outputs: &[&str]) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": "genrule",
        "ruleOutput": outputs,
        "attribute": [
            {"name": "$internal_attr_hash", "type": "STRING", "stringValue": "g"},
            {"name": "$rule_implementation_hash", "type": "STRING", "stringValue": "impl"},
        ],
    }})
    .to_string()
}

fn listed_base() -> Vec<String> {
    vec![
        evaluated("//app:lib", "py_library", "l", &[]),
        evaluated("//app:old", "py_library", "o", &[]),
        evaluated("//app:all", "test_suite", "s1", &["//app:lib_test"]),
        evaluated("//app:lib_test", "py_test", "t", &["//app:lib"]),
        evaluated("//other:uses_lib", "py_library", "u", &["//app:lib"]),
        evaluated("//other:reads_data", "py_library", "r", &["//app:data.txt"]),
    ]
}

fn listed_head() -> Vec<String> {
    vec![
        evaluated("//app:lib", "py_library", "l", &[]),
        evaluated(
            "//app:all",
            "test_suite",
            "s2",
            &["//app:lib_test", "//app:new_test"],
        ),
        evaluated("//app:lib_test", "py_test", "t", &["//app:lib"]),
        evaluated("//app:new_test", "py_test", "n", &["//app:lib"]),
        producing("//app:gen", &["//app:data.txt"]),
        evaluated("//other:uses_lib", "py_library", "u", &["//app:lib"]),
        evaluated("//other:reads_data", "py_library", "r", &["//app:data.txt"]),
    ]
}

const RELISTED: &str = "load(\"//tools:defs.bzl\", \"lib\")\n\nlib(name = \"lib\")\n\nlib(name = \"new_test\")\n\nlib(name = \"gen\")\n";

fn resolve_relisted(prefix: &str, old: &str, head: &str, groups: bool) -> AffectedSelection {
    let scratch = bzl_workspace(prefix);
    let workspace = scratch.path();
    write(workspace, "app/BUILD.bazel", head).unwrap();
    let mut rules = digests_of(workspace, &listed_base());
    if groups {
        let _groups = rules.package_groups.get_or_insert_default();
    }
    let base = Baseline {
        builds: [("app/BUILD.bazel".to_owned(), old.to_owned())].into(),
        rules: Some(rules),
        ..Baseline::default()
    };
    let query = FakeQuery::new(vec![answer(&listed_head()), no_groups()]);
    resolve_affected(
        &[change("app/BUILD.bazel", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        &query,
        &[],
        &[],
        Some(&base),
    )
    .expect("build edit resolves")
}

#[test]
fn a_changed_target_list_selects_the_rules_that_evaluate_differently() {
    let mut selection = resolve_relisted("dx-changed-relisted-", LISTED, RELISTED, true);
    assert_eq!(
        selection.targets,
        strings(&["//app:all", "//app:gen", "//app:new_test", "//app:old"])
    );
    assert_eq!(selection.exact, BTreeSet::from(["//app:all".to_owned()]));
    let differs = "evaluates differently after changes to app/BUILD.bazel";
    assert_eq!(
        selection.widened,
        widened(&[
            ("//app:all", differs),
            ("//app:gen", differs),
            ("//app:new_test", differs),
            ("//app:old", "is gone after changes to app/BUILD.bazel"),
        ])
    );
    let graph = selection.graph.take().expect("graph");
    assert_eq!(
        graph.affected(selection.scopes()),
        strings(&[
            "//app:all",
            "//app:gen",
            "//app:new_test",
            "//other:reads_data"
        ])
    );
}

#[test]
fn a_changed_target_list_with_package_features_keeps_the_whole_package() {
    let features = "package(features = [\"-layering_check\"])\n\n";
    let selection = resolve_relisted(
        "dx-changed-relisted-features-",
        &format!("{features}{LISTED}"),
        &format!("{features}{RELISTED}"),
        true,
    );
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert!(selection.exact.is_empty(), "{:?}", selection.exact);
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "build file app/BUILD.bazel")])
    );
}

#[test]
fn a_changed_target_list_without_baseline_package_groups_keeps_the_whole_package() {
    let selection = resolve_relisted("dx-changed-relisted-groups-", LISTED, RELISTED, false);
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert!(selection.exact.is_empty(), "{:?}", selection.exact);
}

#[test]
fn a_target_list_change_beside_an_exports_files_edit_keeps_the_whole_package() {
    let head = format!("{RELISTED}\nexports_files([\"data.txt\"])\n");
    let selection = resolve_relisted("dx-changed-relisted-exports-", LISTED, &head, true);
    assert_eq!(selection.targets, strings(&["//app:all"]));
    assert_eq!(
        selection.widened,
        widened(&[("//app:all", "build file app/BUILD.bazel")])
    );
}

#[test]
fn a_rule_loading_a_bzl_from_a_repo_that_reads_a_changed_file_evaluates_differently() {
    let scratch = bzl_workspace("dx-changed-digest-watched-");
    let workspace = scratch.path();
    write(workspace, "VERSION", "1.0\n").unwrap();
    write(
        workspace,
        "app/BUILD.bazel",
        "load(\"@stamp//:version.bzl\", \"VERSION\")\n",
    )
    .unwrap();
    let output_base = dx_test_scratch::tempdir("dx-changed-digest-watched-base-");
    write(
        output_base.path(),
        "external/@+stamp+stamp.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let base = digests_of(
        workspace,
        &[
            evaluated("//app:gen", "genrule", "v1", &[]),
            evaluated("//app:kept", "genrule", "k", &[]),
        ],
    );
    let query = FakeQuery::new(vec![
        answer(&[
            evaluated("//app:gen", "genrule", "v2", &[]),
            evaluated("//app:kept", "genrule", "k", &[]),
        ]),
        no_groups(),
    ])
    .with_info(FakeQuery::ok(&format!(
        "{}\n",
        output_base.path().display()
    )));
    let selection = resolve_affected(
        &[change("VERSION", dx_adopt::ChangeKind::Modified)],
        &BTreeSet::new(),
        workspace,
        &query,
        &[],
        &[],
        Some(&base_with(base)),
    )
    .expect("watched change resolves");
    assert_eq!(selection.targets, strings(&["//app:gen"]));
}
