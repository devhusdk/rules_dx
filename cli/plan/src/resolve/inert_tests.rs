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
    assert!(widened.inert.rules.is_empty());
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
    let partial = |stdout: &str| QueryResult {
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
    holding_in("srcs", name, class, srcs, tags)
}

fn holding_in(
    attribute: &str,
    name: &str,
    class: &str,
    files: &[&str],
    tags: &[&str],
) -> serde_json::Value {
    let mut rule = record(name, class, class);
    rule["rule"]["attribute"] = serde_json::json!([
        {"name": attribute, "type": "LABEL_LIST", "stringListValue": files},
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
        (".devcontainer/devcontainer.json", "{}", false),
        (".github/workflows/ci.yml", "a: 1\n", true),
        (".own/BUILD.bazel", "", true),
        (".own/a.json", "{}", true),
        ("docs/api/BUILD.bazel", "", false),
        ("ign/notes.md", "# Notes\n", true),
        ("lib/bundle.json", "{}", false),
        ("lib/dart_config.yaml", "a: 1\n", true),
        ("lib/data.bin", "", false),
        ("lib/.vscode/settings.json", "{}", false),
        ("lib/held.yaml", "a: 1\n", false),
        ("lib/LICENSE", "All rights reserved\n", false),
        ("lib/listed.json", "{}", true),
        ("lib/manual.json", "{}", true),
        ("lib/mine.local.json", "{}", false),
        ("lib/opted_out.json", "{}", false),
        ("lib/package-lock.json", "{}", false),
        ("lib/partly.json", "{}", true),
        ("lib/run", "#!/usr/bin/env bash\n", true),
        ("lib/tool_config.toml", "a = 1\n", true),
        ("new/BUILD.bazel", "", true),
        ("new/a.toml", "a = 1\n", true),
        ("no_build/a.toml", "a = 1\n", true),
        ("skipped/a.yaml", "a: 1\n", true),
        ("third_party/other/BUILD.bazel", "", true),
        (
            "third_party/rules_dx/BUILD.bazel",
            "# gazelle:ignore\n",
            false,
        ),
        ("third_party/rules_dx/rules_dx.MODULE.bazel", "", false),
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
                "//docs/api:BUILD.bazel",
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
        holding(
            "//lib:by_hand",
            "json_library",
            &["//lib:manual.json"],
            &["manual"],
        ),
        holding(
            "//lib:dart_config",
            "dart_config",
            &["//lib:dart_config.yaml"],
            &[],
        ),
        holding(
            "//lib:tool_config",
            "dx_tool_config",
            &["//lib:tool_config.toml"],
            &[],
        ),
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
        let found = crate::resolve::unplaced_files(
            &dx_adopt::SourceTree::settled(root),
            &resolved,
            &placed,
            &answer(&[]),
            &[],
        )
        .expect("files");
        assert!(!found.is_uncertain, "{found:?}");
        found.files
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

fn unplaced_below(
    root: &Path,
    targets: &[&str],
    in_scope: &[serde_json::Value],
    elsewhere: &FakeQuery,
) -> Result<crate::resolve::Unplaced, ResolveError> {
    let placed = ScopedSources::default()
        .widen(&strings(&["//..."]), root, &answer(in_scope), &[])?
        .placed
        .expect("the scope has a tree");
    crate::resolve::unplaced_files(
        &dx_adopt::SourceTree::settled(root),
        &scope(targets),
        &placed,
        elsewhere,
        &[],
    )
}

fn partial(lines: &[serde_json::Value]) -> FakeQuery {
    FakeQuery::new(vec![
        partial_result(lines),
        FakeQuery::ok(""),
        FakeQuery::ok(""),
    ])
}

#[test]
fn a_folder_scope_looks_for_owners_in_the_packages_that_could_hold_the_file() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "BUILD.bazel", "");
    write_file(root, "docs/a.yaml", "a: 1\n");
    write_file(root, "docs/b.yaml", "b: 1\n");
    write_file(root, "docs/api/BUILD.bazel", "");
    write_file(root, "docs/api/c.yaml", "c: 1\n");
    write_file(
        root,
        "other/BUILD.bazel",
        "yaml_library(name = \"far\", srcs = [\"//docs/api:c.yaml\", '@app//docs/api:BUILD.bazel'])\n",
    );
    write_file(root, "unrelated/BUILD.bazel", "");
    let query = answer(&[
        holding("//:near", "yaml_library", &["//:docs/a.yaml"], &[]),
        holding(
            "//other:far",
            "yaml_library",
            &["//docs/api:c.yaml", "//docs/api:BUILD.bazel"],
            &[],
        ),
    ]);
    let found = unplaced_below(root, &["//docs/..."], &[], &query).expect("files");
    assert_eq!(found.files, ["docs/b.yaml"]);
    assert!(!found.is_uncertain, "{found:?}");
    let asked = query.expressions();
    assert!(asked[1].contains("//..."), "{asked:?}");
    assert!(
        asked[0].contains("//:all") && asked[0].contains("//other:all"),
        "{asked:?}"
    );
    assert!(!asked[0].contains("unrelated"), "{asked:?}");
}

fn partial_result(lines: &[serde_json::Value]) -> QueryResult {
    let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
    QueryResult {
        code: Some(crate::resolve::types::KEEP_GOING_PARTIAL),
        ..FakeQuery::ok(&lines.join("\n"))
    }
}

#[test]
fn a_folder_scope_finds_an_owner_that_no_build_file_shows() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "BUILD.bazel", "");
    write_file(root, "docs/a.yaml", "a: 1\n");
    write_file(root, "docs/b.yaml", "b: 1\n");
    write_file(root, "far/BUILD.bazel", "load(\":files.bzl\", \"files\")\n");
    let owner = holding("//far:files", "yaml_library", &["//:docs/a.yaml"], &[]);
    let query = FakeQuery::new(vec![
        FakeQuery::ok(""),
        FakeQuery::ok(&owner.to_string()),
        FakeQuery::ok(&owner.to_string()),
    ]);
    let found = unplaced_below(root, &["//docs/..."], &[], &query).expect("files");
    assert_eq!(found.files, ["docs/b.yaml"]);
    assert!(!found.is_uncertain, "{found:?}");
}

#[test]
fn an_incomplete_folder_answer_is_settled_by_the_whole_workspace() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "BUILD.bazel", "");
    write_file(root, "docs/a.yaml", "a: 1\n");
    let placed = Placed::default();
    let found = crate::resolve::unplaced_files(
        &dx_adopt::SourceTree::settled(root),
        &scope(&["//docs/..."]),
        &placed,
        &answer(&[]),
        &[],
    )
    .expect("files");
    assert_eq!(found.files, ["docs/a.yaml"]);
    assert!(!found.is_uncertain, "{found:?}");
}

#[test]
fn a_file_is_uncertain_when_a_package_of_the_workspace_does_not_load() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "BUILD.bazel", "");
    write_file(root, "docs/a.yaml", "a: 1\n");
    let query = FakeQuery::new(vec![
        FakeQuery::ok(""),
        partial_result(&[]),
        FakeQuery::ok(""),
        FakeQuery::ok(""),
    ]);
    let found = unplaced_below(root, &["//docs/..."], &[], &query).expect("files");
    assert_eq!(found.files, ["docs/a.yaml"]);
    assert!(found.is_uncertain, "{found:?}");
}

#[cfg(unix)]
#[test]
fn only_a_tracked_script_that_cannot_be_read_is_an_error() {
    use std::os::unix::fs::PermissionsExt as _;
    dx_test_scratch::obey_permissions();
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "run", "#!/bin/sh\n");
    let script = root.join("run");
    dx_test_git::init_main(root, root);
    let lock = |mode| {
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(mode)).expect("chmod");
    };
    lock(0o000);
    let found = unplaced_below(root, &["//..."], &[], &answer(&[])).expect("untracked");
    assert_eq!(Vec::from_iter(found.unread.keys()), ["run"]);
    assert!(!found.files.contains(&"run".to_owned()), "{found:?}");
    lock(0o755);
    dx_test_git::commit_all(root, root, "init");
    lock(0o000);
    let error = unplaced_below(root, &["//..."], &[], &answer(&[])).expect_err("unreadable");
    assert_eq!(
        error.location().map(dx_error::Location::file),
        Some("run"),
        "{error}"
    );
}

#[test]
fn dependency_sets_that_cannot_be_read_are_an_error() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "MODULE.bazel", "module(name = \"app\"\n");
    let error = unplaced_below(root, &["//..."], &[], &answer(&[])).expect_err("no module");
    assert!(matches!(error, ResolveError::Config(_)), "{error:?}");
}

#[test]
fn a_partial_answer_keeps_what_it_knows_and_says_that_it_is_partial() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "BUILD.bazel", "");
    write_file(root, "a.yaml", "a: 1\n");
    let held = holding(
        "//:held",
        "starlark_library",
        &["//:BUILD.bazel", "//:MODULE.bazel"],
        &[],
    );
    let placed = ScopedSources::default()
        .widen(&strings(&["//..."]), root, &partial(&[held]), &[])
        .expect("query")
        .placed
        .expect("the scope has a tree");
    let found = crate::resolve::unplaced_files(
        &dx_adopt::SourceTree::settled(root),
        &scope(&["//..."]),
        &placed,
        &answer(&[]),
        &[],
    )
    .expect("files");
    assert_eq!(found.files, ["a.yaml"]);
    assert!(found.is_uncertain, "{found:?}");
}

#[test]
fn a_target_whose_sources_no_check_covers_is_named() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "app/BUILD.bazel", "");
    for file in ["bare.json", "bundled.json", "data.bin", "held.json"] {
        write_file(root, &format!("app/{file}"), "{}");
    }
    let rules_dx = "@@rules_dx+//deploy/private:pub.bzl%_pub_config";
    let holder = |name: &str, key: &str, srcs: &[&str], tags: &[&str]| {
        let mut rule = holding(&format!("//app:{name}"), "_pub_config", srcs, tags);
        rule["rule"]["ruleClassKey"] = serde_json::json!(key);
        rule
    };
    let bare = &["//app:bare.json"][..];
    let mut check = holder(
        "lib.lint",
        rules_dx,
        &[],
        &["dx-check", "dx-lint", "manual"],
    );
    if let Some(attributes) = check["rule"]["attribute"].as_array_mut() {
        attributes.extend([
            serde_json::json!({"name": "owner", "type": "STRING", "stringValue": "lib"}),
            serde_json::json!({"name": "target", "type": "LABEL", "stringValue": "//app:lib"}),
        ]);
    }
    let lines = [
        holder(
            "lib",
            rules_dx,
            &["//app:held.json", "//app:bundle"],
            &["dx-has-checks"],
        ),
        check,
        holding("//app:bundle", "filegroup", &["//app:bundled.json"], &[]),
        holding("//app:more", "filegroup", bare, &[]),
        holder("bare", rules_dx, bare, &[]),
        holder("through_a_filegroup", rules_dx, &["//app:more"], &[]),
        holder("no_lint", rules_dx, bare, &["no-lint"]),
        holder("by_hand", rules_dx, bare, &["manual"]),
        holder("of_the_owner", rules_dx, &["//app:held.json"], &[]),
        holder(
            "of_the_owner_in_a_filegroup",
            rules_dx,
            &["//app:bundled.json"],
            &[],
        ),
        holder("no_source", rules_dx, &["//app:data.bin"], &[]),
        holder("generated", rules_dx, &["//app:generated.json"], &[]),
        holder(
            "third_party",
            "@@rules_other+//:defs.bzl%other_library",
            bare,
            &[],
        ),
        holder("local", "//:defs.bzl%local_library", bare, &[]),
        holding("//app:script", "genrule", bare, &[]),
    ];
    let unchecked = |targets: &[&str], excluded: &[&str]| {
        let resolved = ResolvedScope {
            excluded: strings(excluded),
            ..scope(targets)
        };
        let mut checks = ScopedSources::default()
            .widen(&resolved.targets, root, &answer(&lines), &[])
            .expect("query")
            .checks;
        checks
            .keep_unchecked_sources(&dx_adopt::SourceTree::settled(root))
            .expect("files");
        let selected = checks
            .select(&resolved, &resolved.excluded, crate::args::Command::Lint)
            .expect("select");
        Vec::from_iter(selected.unchecked)
    };
    let named = strings(&[
        "//app:bare",
        "//app:local",
        "//app:third_party",
        "//app:through_a_filegroup",
    ]);
    assert_eq!(unchecked(&["//..."], &[]), named);
    assert_eq!(unchecked(&["//app:all"], &[]), named);
    assert_eq!(unchecked(&["//app:bare"], &[]), named[..1]);
    assert_eq!(unchecked(&["//..."], &["//app/..."]), [""; 0]);
    let covered = ["//app:lib", "//app:no_lint", "//app:no_source"];
    for name in covered {
        assert_eq!(unchecked(&[name], &[]), [""; 0], "{name}");
    }
    for name in ["//app:by_hand", "//app:more", "//app:script"] {
        assert_eq!(unchecked(&[name], &[]), [name]);
        assert!(unchecked(&["//...", name], &[]).contains(&name.to_owned()));
    }
}

#[test]
fn translation_files_are_settled_without_a_check_of_their_own() {
    let line = holding_in(
        "translations",
        "//lib:translated",
        "qt_generate",
        &["//lib:de.ts"],
        &["manual"],
    );
    let settled = settled_files(line.to_string().as_bytes()).unwrap();
    assert!(settled.contains("lib/de.ts"));
}

fn with_inputs(mut rule: serde_json::Value, inputs: &[&str]) -> serde_json::Value {
    rule["rule"]["ruleInput"] = serde_json::json!(inputs);
    rule
}

#[test]
fn a_program_source_that_no_target_lists_is_unplaced() {
    let scratch = workspace("app");
    let root = scratch.path();
    let rows = [
        ("lib/Dockerfile.dev", true),
        ("lib/alias.kt", true),
        ("lib/alone.rs", true),
        ("lib/app.ts", true),
        ("lib/bundled.cc", false),
        ("lib/by_hand.java", false),
        ("lib/data.py", false),
        ("lib/fixture.rb", true),
        ("lib/generated.lua", true),
        ("lib/included.inc", false),
        ("lib/listed.go", true),
        ("lib/notes.txt", false),
        ("lib/opted_out.swift", false),
        ("lib/packed.rs", true),
        ("lib/partly.php", true),
        ("lib/stack.template", false),
        ("lib/stub.pyi", false),
        ("lib/textual.inl", false),
        ("other/far.zig", false),
    ];
    for (path, _) in rows {
        write_file(root, path, "text\n");
    }
    write_file(root, "lib/BUILD.bazel", "");
    write_file(
        root,
        "lib/words.ts",
        "<?xml version=\"1.0\"?>\n<!DOCTYPE TS>\n",
    );
    write_file(root, "user/BUILD.bazel", "x(data = [\"//lib:data.py\"])\n");
    let every = ["no-format", "no-lint", "no-typecheck"];
    let query = answer(&[
        holding("//lib:cc", "cc_library", &["//lib:bundle"], &[]),
        holding("//lib:bundle", "filegroup", &["//lib:bundled.cc"], &[]),
        holding_in(
            "additional_compiler_inputs",
            "//lib:compiler_inputs",
            "cc_binary",
            &["//lib:included"],
            &[],
        ),
        holding("//lib:included", "filegroup", &["//lib:included.inc"], &[]),
        holding_in("pyi_srcs", "//lib:py", "py_library", &["//lib:stubs"], &[]),
        holding("//lib:stubs", "filegroup", &["//lib:stub.pyi"], &[]),
        holding_in(
            "textual_hdrs",
            "//lib:textual_cc",
            "cc_library",
            &["//lib:textual"],
            &[],
        ),
        holding("//lib:textual", "filegroup", &["//lib:textual.inl"], &[]),
        holding(
            "//lib:manual",
            "java_library",
            &["//lib:by_hand.java"],
            &["manual"],
        ),
        with_inputs(
            holding("//user:test", "rust_test", &[], &[]),
            &["//lib:data.py", "//lib:fixtures", "//:other/far.zig"],
        ),
        holding("//lib:fixtures", "filegroup", &["//lib:fixture.rb"], &[]),
        with_inputs(
            holding("//lib:gen", "genrule", &["//lib:generated.lua"], &[]),
            &["//lib:generated.lua"],
        ),
        with_inputs(
            holding("//lib:plain", "filegroup", &["//lib:listed.go"], &[]),
            &["//lib:listed.go"],
        ),
        holding("//lib:out", "filegroup", &["//lib:opted_out.swift"], &every),
        holding(
            "//lib:docs",
            "starlark_doc_extract",
            &["//lib:all_files"],
            &[],
        ),
        holding("//lib:all_files", "filegroup", &["//lib:packed.rs"], &[]),
        holding(
            "//lib:part",
            "filegroup",
            &["//lib:partly.php"],
            &every[..2],
        ),
        with_inputs(record("//lib:name", "alias", "alias"), &["//lib:alias.kt"]),
    ]);
    let placed = Placed {
        complete: true,
        files: ["MODULE.bazel", "lib/BUILD.bazel", "user/BUILD.bazel"]
            .map(str::to_owned)
            .into(),
        ..Placed::default()
    };
    let found = crate::resolve::unplaced_files(
        &dx_adopt::SourceTree::settled(root),
        &scope(&["//..."]),
        &placed,
        &query,
        &[],
    )
    .expect("files");
    let want: Vec<&str> = rows
        .iter()
        .filter(|(_, is_unplaced)| *is_unplaced)
        .map(|(path, _)| *path)
        .collect();
    assert_eq!(found.files, want);
    assert!(!found.is_uncertain, "{found:?}");
    let asked = query.expressions();
    assert!(
        asked[0].contains("//lib:all") && asked[0].contains("//user:all"),
        "{asked:?}"
    );
}

#[test]
fn a_program_source_is_looked_up_in_the_whole_workspace_before_it_is_unplaced() {
    let scratch = workspace("app");
    let root = scratch.path();
    write_file(root, "lib/BUILD.bazel", "");
    write_file(root, "lib/a.rs", "");
    write_file(root, "lib/b.rs", "");
    let owner = with_inputs(
        holding("//far:files", "rust_test", &[], &[]),
        &["//lib:a.rs"],
    );
    let complete = FakeQuery::ok(&owner.to_string());
    for (everywhere, is_uncertain) in [(complete, false), (partial_result(&[owner]), true)] {
        let found = crate::resolve::unplaced_files(
            &dx_adopt::SourceTree::settled(root),
            &scope(&["//lib/..."]),
            &Placed {
                complete: true,
                files: ["lib/BUILD.bazel".to_owned()].into(),
                ..Placed::default()
            },
            &FakeQuery::new(vec![FakeQuery::ok(""), everywhere]),
            &[],
        )
        .expect("files");
        assert_eq!(found.files, ["lib/b.rs"]);
        assert_eq!(found.is_uncertain, is_uncertain, "{found:?}");
    }
}

#[test]
fn a_source_that_a_dx_target_uses_but_does_not_check_is_named_with_the_target() {
    let scratch = workspace("app");
    let root = scratch.path();
    let rows = [
        ("lib/checked_elsewhere.go", None),
        ("lib/checked_elsewhere.json", None),
        ("lib/config.json", Some("//lib:app")),
        ("lib/data.go", None),
        ("lib/data_and_embedded.go", None),
        ("lib/embedded.go", Some("//lib:app")),
        ("lib/main.go", None),
        ("lib/of_an_own_rule.go", None),
        ("lib/opted_out.go", None),
        ("lib/template.rs", Some("//lib:app")),
        ("lib/used_twice.go", Some("//lib:app")),
        ("lib/user.go", Some("//lib:user")),
        ("lib/user.xml", Some("//lib:web")),
    ];
    write_file(root, "lib/BUILD.bazel", "");
    for (path, _) in rows {
        write_file(root, path, "text\n");
    }
    let forward = |name: &str, srcs: &[&str]| {
        let upstream = format!("{name}_upstream");
        let mut rule = with_inputs(
            holding(name, "_go_library_forward", srcs, &["dx-has-checks"]),
            &[srcs, &[upstream.as_str()]].concat(),
        );
        rule["rule"]["attribute"]
            .as_array_mut()
            .expect("attributes")
            .push(
                serde_json::json!({"name": "upstream", "type": "LABEL", "stringValue": upstream}),
            );
        rule
    };
    let every = ["no-format", "no-lint", "no-typecheck"];
    let lines = [
        forward("//lib:app", &["//lib:main.go"]),
        with_inputs(
            holding_in(
                "data",
                "//lib:app_upstream",
                "go_library",
                &["//lib:data.go", "//lib:data_and_embedded.go"],
                &["manual"],
            ),
            &[
                "//lib:checked_elsewhere.go",
                "//lib:checked_elsewhere.json",
                "//lib:config.json",
                "//lib:data.go",
                "//lib:data_and_embedded.go",
                "//lib:embedded.go",
                "//lib:main.go",
                "//lib:opted_out.go",
                "//lib:template.rs",
                "//lib:used_twice.go",
            ],
        ),
        forward("//lib:other", &["//lib:checked_elsewhere.go"]),
        forward("//lib:user", &[]),
        with_inputs(
            holding("//lib:user_upstream", "go_library", &[], &["manual"]),
            &["//lib:used_twice.go", "//lib:user.go"],
        ),
        forward("//lib:web", &[]),
        with_inputs(
            holding("//lib:web_upstream", "java_library", &[], &["manual"]),
            &["//lib:user.xml"],
        ),
        with_inputs(
            holding("//lib:own", "own_rule", &[], &[]),
            &["//lib:of_an_own_rule.go"],
        ),
        holding("//lib:out", "filegroup", &["//lib:opted_out.go"], &every),
    ];
    let mut want: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, target) in rows {
        if let Some(target) = target {
            want.entry(target.to_owned())
                .or_default()
                .push(path.to_owned());
        }
    }
    let texts = ["lib/config.json", "lib/user.xml"];
    let is_text = |file: &String| texts.contains(&file.as_str());
    let programs_only: BTreeMap<String, Vec<String>> = want
        .iter()
        .map(|(target, files)| {
            let programs = files.iter().filter(|file| !is_text(file)).cloned();
            (target.clone(), programs.collect::<Vec<_>>())
        })
        .filter(|(_, files)| !files.is_empty())
        .collect();
    for files in want.values_mut() {
        files.sort_by_key(|file| !is_text(file));
    }
    let every_file: Vec<String> = want.values().flatten().cloned().collect();
    let text = lines.each_ref().map(ToString::to_string).join("\n");
    let checked = [
        "MODULE.bazel",
        "lib/BUILD.bazel",
        "lib/checked_elsewhere.json",
    ];
    for (everywhere, placed, files, unsourced, is_failing) in [
        (FakeQuery::ok(&text), &[][..], Vec::new(), want, true),
        (
            FakeQuery::ok(&text),
            &texts,
            Vec::new(),
            programs_only,
            false,
        ),
        (
            partial_result(&lines),
            &[],
            every_file,
            BTreeMap::new(),
            false,
        ),
    ] {
        let query = FakeQuery::new(vec![FakeQuery::ok(&text), everywhere]);
        let found = crate::resolve::unplaced_files(
            &dx_adopt::SourceTree::settled(root),
            &scope(&["//..."]),
            &Placed {
                complete: true,
                files: checked
                    .iter()
                    .chain(placed)
                    .map(|file| (*file).to_owned())
                    .collect(),
                ..Placed::default()
            },
            &query,
            &[],
        )
        .expect("files");
        assert_eq!(BTreeSet::from_iter(found.files), BTreeSet::from_iter(files));
        assert_eq!(found.unsourced, unsourced);
        assert_eq!(found.is_failing, is_failing);
        assert_eq!(query.expressions().len(), 2);
    }
}

#[test]
fn only_a_loaded_scope_without_a_test_rule_or_suite_has_no_test_rules() {
    let scratch = tempdir("dx-inert-testless-");
    let library = record("//app:lib", "rust_library", "@@r//:r.bzl%rust_library");
    let test = record("//app:lib_test", "rust_test", "@@r//:r.bzl%rust_test");
    let mut check = record(
        "//app:lib_check_test",
        "freshness_test",
        "@@r//:r.bzl%freshness_test",
    );
    check["rule"]["attribute"] = serde_json::json!([
        {"name": "tags", "type": "STRING_LIST", "stringListValue": ["dx-check", "dx-lint"]},
        {"name": "owner", "type": "STRING", "stringValue": "lib"},
        {"name": "target", "type": "LABEL", "stringValue": "//app:lib"},
    ]);
    let rows = [
        (vec![library.clone()], 0, true),
        (vec![library.clone(), test], 0, false),
        (vec![library.clone(), suite("//app:all", &[])], 0, false),
        (vec![library.clone(), check], 0, false),
        (vec![library], 3, false),
    ];
    for (lines, code, expected) in rows {
        let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
        let mut listed = FakeQuery::ok(&format!("{}\n", lines.join("\n")));
        listed.code = Some(code);
        let query = FakeQuery::new(vec![listed, FakeQuery::ok(""), FakeQuery::ok("")]);
        let facts = query_inert(&strings(&["//..."]), scratch.path(), &query, &[]).expect("query");
        assert_eq!(
            facts.inert.no_test_rules(),
            expected,
            "{lines:?} exit {code}"
        );
    }
}
