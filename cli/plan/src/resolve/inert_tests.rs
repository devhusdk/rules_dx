use super::*;
use crate::resolve::FakeQuery;
use crate::resolve::ScopedSources;
use crate::resolve::exclude::bazel_labels;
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

fn answer(lines: &[serde_json::Value]) -> FakeQuery {
    let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
    FakeQuery::new(vec![
        FakeQuery::ok(&format!("{}\n", lines.join("\n"))),
        FakeQuery::ok(""),
    ])
}

fn records(rows: &[(&str, &str, &str)]) -> FakeQuery {
    let lines: Vec<serde_json::Value> = rows
        .iter()
        .map(|(name, class, key)| record(name, class, key))
        .collect();
    answer(&lines)
}

fn inert_free(
    resolved: ResolvedScope,
    workspace: &Path,
    query: &FakeQuery,
) -> Result<ResolvedScope, ResolveError> {
    let widened = ScopedSources::default().widen(&resolved.targets, workspace, query, &[])?;
    Ok(exclude_inert(resolved, &widened.inert))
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
fn pattern_targets_of_inert_kinds_become_negative_patterns() {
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
    let got = inert_free(
        scope(&["//app/...", "//app:named_srcs"]),
        scratch.path(),
        &query,
    )
    .expect("query");
    assert_eq!(
        bazel_labels(&got),
        strings(&[
            "//app/...",
            "//app:named_srcs",
            "-//third_party/...",
            "-//app:cross",
            "-//app:release_config",
            "-//app:srcs",
        ])
    );
}

#[test]
fn named_and_excluded_targets_are_not_negated_again() {
    let scratch = workspace("app");
    let query = records(&[
        ("//app:srcs", "filegroup", "filegroup"),
        ("//app:docs", "filegroup", "filegroup"),
        ("//third_party/x:files", "filegroup", "filegroup"),
    ]);
    let got = inert_free(scope(&["//...", "//app:srcs"]), scratch.path(), &query).expect("query");
    assert_eq!(
        bazel_labels(&got),
        strings(&["//...", "//app:srcs", "-//third_party/...", "-//app:docs"])
    );
}

#[test]
fn check_targets_are_read_from_the_same_answer() {
    let scratch = workspace("app");
    let mut owner = record("//app:lib", "rust_library", "rust_library");
    owner["rule"]["attribute"] = serde_json::json!([
        {"name": "tags", "type": "STRING_LIST", "stringListValue": ["dx-has-checks"]},
    ]);
    let mut check = record("//app:lib.lint", "filegroup", "filegroup");
    check["rule"]["attribute"] = serde_json::json!([
        {"name": "owner", "type": "STRING", "stringValue": "lib"},
        {"name": "tags", "type": "STRING_LIST", "stringListValue": ["dx-check", "dx-lint"]},
        {"name": "target", "type": "LABEL", "stringValue": "//app:lib"},
    ]);
    let resolved = scope(&["//..."]);
    let widened = ScopedSources::default()
        .widen(
            &resolved.targets,
            scratch.path(),
            &answer(&[owner, check]),
            &[],
        )
        .expect("query");
    assert_eq!(widened.inert, Inert::default());
    let selected = widened
        .checks
        .select(&resolved, &[], crate::args::Command::Lint)
        .expect("select");
    assert_eq!(selected.labels(), strings(&["//app:lib.lint"]));
}

#[test]
fn a_broken_package_does_not_hide_a_missing_check_elsewhere() {
    let scratch = workspace("app");
    let lines = ["//third_party:lib", "//app:lib"].map(|name| {
        let mut owner = record(name, "rust_library", "rust_library");
        owner["rule"]["attribute"] = serde_json::json!([
            {"name": "tags", "type": "STRING_LIST", "stringListValue": ["dx-has-checks"]},
        ]);
        owner.to_string()
    });
    let partial = |stdout: &str| crate::resolve::QueryResult {
        code: Some(crate::resolve::types::KEEP_GOING_PARTIAL),
        ..FakeQuery::ok(stdout)
    };
    let query = FakeQuery::new(vec![
        partial(&lines.join("\n")),
        FakeQuery::ok("//app:lib\n"),
        partial("//third_party:lib\n"),
    ]);
    let resolved = scope(&["//..."]);
    let error = ScopedSources::default()
        .widen(&resolved.targets, scratch.path(), &query, &[])
        .expect("query")
        .checks
        .select(&resolved, &resolved.excluded, crate::args::Command::Lint)
        .expect_err("only an excluded package is broken");
    assert!(error.to_string().contains("//app:lib"), "{error}");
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
    let got = inert_free(scope(&["//app/..."]), scratch.path(), &query).expect("query");
    assert_eq!(got.excluded, strings(&["//third_party/...", "//app:docs"]));
}

#[test]
fn a_suite_is_negated_only_when_every_test_in_it_is_inert() {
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
    let got = inert_free(scope(&["//app/..."]), scratch.path(), &query).expect("query");
    assert_eq!(
        got.excluded,
        strings(&[
            "//third_party/...",
            "//app:arm_build_test",
            "//app:x86_build_test",
            "//app:host_tests",
        ])
    );
}

#[test]
fn a_build_that_runs_the_tests_keeps_inert_tests_and_their_suites() {
    let scratch = workspace("app");
    let query = answer(&[
        record("//app:x86_build_test", "build_test", BUILD_TEST),
        record("//app:srcs", "filegroup", "filegroup"),
        suite("//app:host_tests", &["//app:x86_build_test"]),
    ]);
    let widened = ScopedSources::default()
        .widen(&strings(&["//app/..."]), scratch.path(), &query, &[])
        .expect("query");
    let got = exclude_inert(scope(&["//app/..."]), &widened.inert.without_tests());
    assert_eq!(got.excluded, strings(&["//third_party/...", "//app:srcs"]));
}

#[test]
fn targets_in_other_repositories_are_left_to_the_aspects() {
    let scratch = workspace("app");
    let query = records(&[
        ("@@foo+//pkg:x", "filegroup", "filegroup"),
        ("//app:srcs", "filegroup", "filegroup"),
    ]);
    let got = inert_free(
        scope(&["//app/...", "@foo//pkg/..."]),
        scratch.path(),
        &query,
    )
    .expect("query");
    assert_eq!(got.excluded, strings(&["//third_party/...", "//app:srcs"]));
}

#[test]
fn a_kept_target_is_still_built() {
    let scratch = workspace("app");
    let query = records(&[
        ("//app:docs", "filegroup", "filegroup"),
        ("//app:srcs", "filegroup", "filegroup"),
    ]);
    let mut resolved = scope(&["//app/...", "//app:srcs"]);
    resolved.kept = strings(&["//app:srcs"]);
    let got = inert_free(resolved, scratch.path(), &query).expect("query");
    assert_eq!(
        bazel_labels(&got),
        strings(&[
            "//app/...",
            "-//third_party/...",
            "-//app:docs",
            "//app:srcs"
        ])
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
        inert_free(scope(&["//..."]), consumer.path(), &records(&row)).expect("consumer");
    assert_eq!(in_consumer.excluded, strings(&["//third_party/..."]));
    let root = workspace("rules_dx");
    let in_root = inert_free(scope(&["//..."]), root.path(), &records(&row)).expect("root");
    assert_eq!(
        in_root.excluded,
        strings(&["//third_party/...", "//deploy:release_config"])
    );
}

#[test]
fn named_labels_are_built_even_when_inert() {
    let scratch = workspace("app");
    let inert = ScopedSources::default()
        .widen(
            &strings(&["//app/..."]),
            scratch.path(),
            &records(&[("//app:srcs", "filegroup", "filegroup")]),
            &[],
        )
        .expect("query")
        .inert;
    let resolved = scope(&["//app:srcs", "//app:lib"]);
    assert_eq!(exclude_inert(resolved.clone(), &inert), resolved);
}

#[test]
fn the_scope_query_also_finds_the_inert_targets() {
    let scratch = workspace("app");
    let only_answer = [
        record("//app:srcs", "filegroup", "filegroup"),
        record("//app:lib", "rust_library", RUST_TEST),
    ]
    .map(|line| line.to_string())
    .join("\n");
    let query = FakeQuery::new(vec![FakeQuery::ok(&only_answer)]);
    let widened = ScopedSources::default()
        .widen(&strings(&["//app/..."]), scratch.path(), &query, &[])
        .expect("query");
    let got = exclude_inert(scope(&["//app/..."]), &widened.inert);
    assert_eq!(got.excluded, strings(&["//third_party/...", "//app:srcs"]));
}

#[test]
fn a_record_that_is_not_json_is_a_query_error() {
    let scratch = workspace("app");
    let query = FakeQuery::new(vec![FakeQuery::ok("not json\n")]);
    let error = inert_free(scope(&["//app/..."]), scratch.path(), &query).expect_err("malformed");
    assert!(
        matches!(error, ResolveError::QueryFailed { .. }),
        "{error:?}"
    );
}

fn holding(name: &str, class: &str, srcs: &[&str], tags: &[&str]) -> serde_json::Value {
    let mut rule = record(name, class, class);
    rule["rule"]["attribute"] = serde_json::json!([
        {"name": "srcs", "type": "LABEL_LIST", "stringListValue": srcs},
        {"name": "tags", "type": "STRING_LIST", "stringListValue": tags},
    ]);
    rule
}

#[test]
fn a_file_that_no_target_checks_is_unplaced() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "REPO.bazel", "ignore_directories([\"vendor\"])\n");
    write_file(root, "BUILD.bazel", "# gazelle:exclude skipped\n");
    write_file(root, "ign/BUILD.bazel", "# gazelle:ignore\n");
    write_file(root, "lib/BUILD.bazel", "");
    let rows = [
        ("ign/notes.md", "# Notes\n", true),
        ("lib/bundle.json", "{}", false),
        ("lib/data.bin", "", false),
        ("lib/held.yaml", "a: 1\n", false),
        ("lib/LICENSE", "All rights reserved\n", false),
        ("lib/listed.json", "{}", true),
        ("lib/mine.local.json", "{}", false),
        ("lib/opted_out.json", "{}", false),
        ("lib/package-lock.json", "{}", false),
        ("lib/partly.json", "{}", true),
        ("lib/run", "#!/usr/bin/env bash\n", true),
        ("new/BUILD.bazel", "", true),
        ("new/a.toml", "a = 1\n", true),
        ("no_build/a.toml", "a = 1\n", true),
        ("skipped/a.yaml", "a: 1\n", true),
        ("vendor/a.yaml", "a: 1\n", false),
    ];
    for (path, text, _) in rows {
        write_file(root, path, text);
    }
    let every = ["no-format", "no-lint", "no-typecheck"];
    let lines = [
        holding(
            "//:starlark_files",
            "starlark_library",
            &[
                "//:BUILD.bazel",
                "//:MODULE.bazel",
                "//:REPO.bazel",
                "//ign:BUILD.bazel",
                "//lib:BUILD.bazel",
            ],
            &[],
        ),
        holding(
            "//lib:yaml_files",
            "yaml_library",
            &["//lib:held.yaml", "//lib:bundle"],
            &[],
        ),
        holding("//lib:bundle", "filegroup", &["//lib:bundle.json"], &[]),
        holding("//lib:plain", "filegroup", &["//lib:listed.json"], &[]),
        holding(
            "//lib:part",
            "filegroup",
            &["//lib:partly.json"],
            &every[..2],
        ),
        holding("//lib:out", "filegroup", &["//lib:opted_out.json"], &every),
    ];
    let unplaced = |targets: &[&str], excluded: &[&str]| {
        let resolved = ResolvedScope {
            excluded: strings(excluded),
            ..scope(targets)
        };
        let placed = ScopedSources::default()
            .widen(&strings(&["//..."]), root, &answer(&lines), &[])
            .expect("query")
            .placed
            .expect("a complete answer");
        crate::resolve::unplaced_files(&dx_adopt::SourceTree::settled(root), &resolved, &placed)
            .expect("files")
    };
    let want: Vec<&str> = rows
        .iter()
        .filter(|(_, _, is_unplaced)| *is_unplaced)
        .map(|(path, _, _)| *path)
        .collect();
    let mut found = unplaced(&["//..."], &[]);
    found.sort();
    let mut sorted = want;
    sorted.sort_unstable();
    assert_eq!(found, sorted);
    assert_eq!(
        unplaced(&["//new/..."], &[]),
        ["new/BUILD.bazel", "new/a.toml"]
    );
    assert_eq!(unplaced(&["//new:all", "//new:a"], &[]), [""; 0]);
    assert_eq!(unplaced(&["//new/..."], &["//new/..."]), [""; 0]);
}

#[test]
fn a_partial_answer_places_nothing_for_sure() {
    let scratch = workspace("app");
    let query = FakeQuery::new(vec![
        crate::resolve::QueryResult {
            code: Some(crate::resolve::types::KEEP_GOING_PARTIAL),
            ..FakeQuery::ok("")
        },
        FakeQuery::ok(""),
        FakeQuery::ok(""),
    ]);
    let widened = ScopedSources::default()
        .widen(&strings(&["//..."]), scratch.path(), &query, &[])
        .expect("query");
    assert_eq!(widened.placed, None);
}
