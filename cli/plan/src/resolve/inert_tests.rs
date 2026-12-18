use super::*;
use crate::resolve::exclude::bazel_labels;
use crate::resolve::{FakeQuery, NeverQuery, QueryResult};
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

fn record(name: &str, class: &str, key: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "RULE",
        "rule": {"name": name, "ruleClass": class, "ruleClassKey": key},
    })
}

fn suite(name: &str, tests: &[&str]) -> serde_json::Value {
    let mut suite = record(name, "test_suite", "test_suite");
    suite["rule"]["attribute"] = serde_json::json!([
        {"name": "tests", "type": "LABEL_LIST", "stringListValue": tests},
    ]);
    suite
}

fn tagged(name: &str, key: &str, tags: &[&str]) -> serde_json::Value {
    let mut rule = record(name, key.rsplit('%').next().unwrap_or(key), key);
    rule["rule"]["attribute"] = serde_json::json!([
        {"name": "tags", "type": "STRING_LIST", "stringListValue": tags},
    ]);
    rule
}

fn answer(lines: &[serde_json::Value]) -> FakeQuery {
    let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
    FakeQuery::new(vec![FakeQuery::ok(&format!("{}\n", lines.join("\n")))])
}

fn records(rows: &[(&str, &str, &str)]) -> FakeQuery {
    let lines: Vec<serde_json::Value> = rows
        .iter()
        .map(|(name, class, key)| record(name, class, key))
        .collect();
    answer(&lines)
}

const BUILD_TEST: &str = "@@bazel_skylib+//rules:build_test.bzl%build_test";

const RUST_TEST: &str = "@@rules_rs++rules_rust+rules_rust//rust/private:rust.bzl%rust_test";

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
fn a_complete_query_names_only_the_rules_that_can_report() {
    let scratch = workspace("app");
    let query = records(&[
        ("//app:srcs", "filegroup", "filegroup"),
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
        strings(&["//app:named_srcs", "//app:lib", "//app:bin"])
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
        ("//app:all", "filegroup", "filegroup"),
        ("//app:*", "filegroup", "filegroup"),
        ("//app:all-targets", "filegroup", "filegroup"),
        ("//app:docs", "filegroup", "filegroup"),
    ]);
    let got = exclude_inert(scope(&["//app/..."]), scratch.path(), &query, &[]).expect("query");
    assert_eq!(
        bazel_labels(&got),
        strings(&["//app:all", "//app:*", "//app:all-targets"])
    );
}

#[test]
fn a_suite_is_dropped_only_when_every_test_in_it_is_inert() {
    let scratch = workspace("app");
    let query = answer(&[
        record("//app:x86_build_test", "build_test", BUILD_TEST),
        record("//app:arm_build_test", "build_test", BUILD_TEST),
        record("//app:unit_test", "rust_test", RUST_TEST),
        suite(
            "//app:host_tests",
            &["//app:x86_build_test", "//app:arm_build_test"],
        ),
        suite("//app:mixed", &["//app:x86_build_test", "//app:unit_test"]),
        suite("//app:outside", &["//other:x86_build_test"]),
        suite("//app:package_tests", &[]),
    ]);
    let got = exclude_inert(scope(&["//app/..."]), scratch.path(), &query, &[]).expect("query");
    assert_eq!(
        bazel_labels(&got),
        strings(&[
            "//app:unit_test",
            "//app:mixed",
            "//app:outside",
            "//app:package_tests",
        ])
    );
}

#[test]
fn targets_in_other_repositories_are_left_to_the_aspects() {
    let scratch = workspace("app");
    let query = records(&[
        ("@@foo+//pkg:x", "filegroup", "filegroup"),
        ("//app:srcs", "filegroup", "filegroup"),
    ]);
    let got = exclude_inert(
        scope(&["//app/...", "@foo//pkg/..."]),
        scratch.path(),
        &query,
        &[],
    )
    .expect("query");
    assert_eq!(bazel_labels(&got), strings(&["@@foo+//pkg:x"]));
}

#[test]
fn a_kept_target_is_queried_as_named_and_still_built() {
    let scratch = workspace("app");
    let query = records(&[
        ("//app:docs", "filegroup", "filegroup"),
        ("//app:lib", "rust_test", RUST_TEST),
    ]);
    let mut resolved = scope(&["//app/...", "//app:srcs"]);
    resolved.kept = strings(&["//app:srcs"]);
    let got = exclude_inert(resolved, scratch.path(), &query, &[]).expect("query");
    assert_eq!(bazel_labels(&got), strings(&["//app:lib", "//app:srcs"]));
    let expression = &query.expressions()[0];
    assert!(
        expression.contains("except set(\"//app:srcs\")"),
        "{expression}"
    );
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
    assert_eq!(
        bazel_labels(&in_consumer),
        strings(&["//deploy:release_config"])
    );
    let root = workspace("rules_dx");
    let in_root = exclude_inert(scope(&["//..."]), root.path(), &records(&row), &[]).expect("root");
    assert_eq!(
        bazel_labels(&in_root),
        strings(&["//...", "-//third_party/...", "-//deploy:release_config"])
    );
}

#[test]
fn manual_rules_under_a_pattern_stay_out_of_the_build() {
    let scratch = workspace("app");
    let query = answer(&[
        tagged("//app:unit_test", RUST_TEST, &["no-sandbox"]),
        tagged("//app:soak_test", RUST_TEST, &["manual"]),
        tagged("//app:docs", "filegroup", &["manual"]),
    ]);
    let got = exclude_inert(scope(&["//app/..."]), scratch.path(), &query, &[]).expect("query");
    assert_eq!(bazel_labels(&got), strings(&["//app:unit_test"]));
}

#[test]
fn a_partial_query_keeps_the_patterns_so_bazel_reports_broken_packages() {
    let scratch = workspace("app");
    let lines = [
        record("//app:srcs", "filegroup", "filegroup").to_string(),
        record("//app:lib", "rust_test", RUST_TEST).to_string(),
    ];
    let query = FakeQuery::new(vec![QueryResult {
        code: Some(3),
        stdout: format!("{}\n", lines.join("\n")).into_bytes(),
        stderr: b"ERROR: no such package 'app/broken'".to_vec(),
    }]);
    let got = exclude_inert(scope(&["//app/..."]), scratch.path(), &query, &[]).expect("partial");
    assert_eq!(
        bazel_labels(&got),
        strings(&["//app/...", "-//third_party/...", "-//app:srcs"])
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
