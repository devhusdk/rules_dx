use super::*;
use crate::resolve::exclude::bazel_labels;
use crate::resolve::{FakeQuery, NeverQuery};
use dx_process::Scope;
use dx_test_scratch::{TempDir, tempdir, write_file};
use dx_testing::cli::strings;

fn scope(targets: &[&str]) -> ResolvedScope {
    ResolvedScope {
        scope: Scope::ResolvedOwners(strings(targets)),
        targets: strings(targets),
        excluded: strings(&["//third_party/..."]),
        kept: Vec::new(),
    }
}

fn record(name: &str, class: &str, key: &str) -> String {
    serde_json::json!({
        "type": "RULE",
        "rule": {"name": name, "ruleClass": class, "ruleClassKey": key},
    })
    .to_string()
}

fn records(rows: &[(&str, &str, &str)]) -> FakeQuery {
    let lines: Vec<String> = rows
        .iter()
        .map(|(name, class, key)| record(name, class, key))
        .collect();
    FakeQuery::new(vec![FakeQuery::ok(&format!("{}\n", lines.join("\n")))])
}

fn workspace(module: &str) -> TempDir {
    let scratch = tempdir("dx-inert-");
    write_file(
        scratch.path(),
        "MODULE.bazel",
        &format!("module(name = \"{module}\")\n"),
    );
    scratch
}

#[test]
fn pattern_targets_of_inert_kinds_become_negative_patterns() {
    let scratch = workspace("app");
    let query = records(&[
        ("//app:srcs", "filegroup", "filegroup"),
        ("//app:host_tests", "test_suite", "test_suite"),
        (
            "//app:cross",
            "platform_transition_filegroup",
            "@@bazel_lib+//lib:transitions.bzl%platform_transition_filegroup",
        ),
        (
            "//app:release_config",
            "_github_config",
            "@@rules_dx+//deploy/private:github.bzl%_github_config",
        ),
        (
            "//app:lib",
            "rust_library",
            "@@rules_rs++rules_rust+rules_rust//rust/private:rust.bzl%rust_library",
        ),
        (
            "//app:bin",
            "sh_binary",
            "@@rules_shell+//shell/private:sh_binary.bzl%sh_binary",
        ),
    ]);
    let got = exclude_inert(
        scope(&["//app/...", "//app:named_srcs"]),
        scratch.path(),
        &query,
        &[],
    )
    .expect("query");
    assert_eq!(
        bazel_labels(&got),
        strings(&[
            "//app/...",
            "//app:named_srcs",
            "-//third_party/...",
            "-//app:srcs",
            "-//app:host_tests",
            "-//app:cross",
            "-//app:release_config",
        ])
    );
    let expression = &query.expressions()[0];
    assert!(
        expression.contains("except set(\"//app:named_srcs\")"),
        "{expression}"
    );
    assert!(
        expression.contains("except set(\"//third_party/...\")"),
        "{expression}"
    );
}

#[test]
fn a_target_named_like_a_wildcard_stays_in_the_build() {
    let scratch = workspace("app");
    let query = records(&[
        ("//app:all", "test_suite", "test_suite"),
        ("//app:all-targets", "filegroup", "filegroup"),
        ("//app:docs", "filegroup", "filegroup"),
    ]);
    let got = exclude_inert(scope(&["//app/..."]), scratch.path(), &query, &[]).expect("query");
    assert_eq!(got.excluded, strings(&["//third_party/...", "//app:docs"]));
}

#[test]
fn main_repo_rule_files_match_only_in_rules_dx_itself() {
    let row = [(
        "//deploy:release_config",
        "_github_config",
        "//deploy/private:github.bzl%_github_config",
    )];
    let consumer = workspace("app");
    let in_consumer =
        exclude_inert(scope(&["//..."]), consumer.path(), &records(&row), &[]).expect("consumer");
    assert_eq!(in_consumer.excluded, strings(&["//third_party/..."]));
    let root = workspace("rules_dx");
    let in_root = exclude_inert(scope(&["//..."]), root.path(), &records(&row), &[]).expect("root");
    assert_eq!(
        in_root.excluded,
        strings(&["//third_party/...", "//deploy:release_config"])
    );
}

#[test]
fn named_labels_skip_the_inert_query() {
    let resolved = scope(&["//app:srcs", "//app:lib"]);
    let got = exclude_inert(resolved.clone(), Path::new("/w"), &NeverQuery, &[]).expect("none");
    assert_eq!(got, resolved);
}

#[test]
fn a_record_that_is_not_json_is_a_query_error() {
    let scratch = workspace("app");
    let query = FakeQuery::new(vec![FakeQuery::ok("not json\n")]);
    let error =
        exclude_inert(scope(&["//app/..."]), scratch.path(), &query, &[]).expect_err("malformed");
    assert!(
        matches!(error, ResolveError::QueryFailed { .. }),
        "{error:?}"
    );
}
