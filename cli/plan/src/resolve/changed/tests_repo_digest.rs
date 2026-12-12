use super::repo_affected::resolve_changed_repos;
use super::repo_digest::{RepoDigests, changed_repos, repo_digests};
use super::tests_support::graph;
use crate::resolve::FakeQuery;
use dx_test_scratch::write;
use dx_testing::cli::strings;

fn show_repo(repos: &[(&str, &str, &str)]) -> String {
    repos
        .iter()
        .map(|entry| {
            let (name, url, patch) = (&entry.0, &entry.1, &entry.2);
            serde_json::json!({
                "canonicalName": name,
                "repoRuleName": "http_archive",
                "attribute": [
                    {"name": "urls", "type": "STRING_LIST", "stringListValue": [url]},
                    {"name": "patches", "type": "LABEL_LIST", "stringListValue": [patch]},
                ],
            })
            .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn digests(workspace: &std::path::Path, repos: &[(&str, &str, &str)]) -> RepoDigests {
    let query = FakeQuery::new(vec![FakeQuery::ok(&show_repo(repos))]);
    repo_digests(workspace, &query, &[]).expect("digests")
}

fn workspace(prefix: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(prefix);
    write(scratch.path(), "MODULE.bazel", "module(name = \"root\")\n").unwrap();
    write(scratch.path(), "BUILD.bazel", "").unwrap();
    write(scratch.path(), "patches/a.patch", "one\n").unwrap();
    scratch
}

const HUB: &str = "aspect_rules_js++npm+npm__lodash";
const OTHER: &str = "aspect_rules_js++npm+npm__left-pad";
const PATCH: &str = "//patches:a.patch";

#[test]
fn digests_ask_bazel_for_every_repo_once() {
    let scratch = workspace("dx-repo-digest-argv-");
    let query = FakeQuery::new(vec![FakeQuery::ok(&show_repo(&[(HUB, "u", PATCH)]))]);
    let found = repo_digests(scratch.path(), &query, &[]).expect("digests");
    let calls = query.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.ends_with(&strings(&[
        "mod",
        "show_repo",
        "--all_repos",
        "--output=streamed_jsonproto"
    ])));
    assert_eq!(found.len(), 1);
}

#[test]
fn only_repos_whose_definition_changed_are_reported() {
    let scratch = workspace("dx-repo-digest-diff-");
    let base = digests(scratch.path(), &[(HUB, "u1", PATCH), (OTHER, "x", PATCH)]);
    let same = digests(scratch.path(), &[(HUB, "u1", PATCH), (OTHER, "x", PATCH)]);
    assert!(changed_repos(&base, &same).is_empty());
    let head = digests(
        scratch.path(),
        &[
            (HUB, "u2", PATCH),
            (OTHER, "x", PATCH),
            ("added+", "y", PATCH),
        ],
    );
    assert_eq!(
        changed_repos(&base, &head).into_iter().collect::<Vec<_>>(),
        ["added+", HUB]
    );
}

#[test]
fn local_patch_contents_are_part_of_the_digest() {
    let scratch = workspace("dx-repo-digest-patch-");
    let before = digests(scratch.path(), &[(HUB, "u", PATCH), (OTHER, "x", "")]);
    write(scratch.path(), "patches/a.patch", "two\n").unwrap();
    let after = digests(scratch.path(), &[(HUB, "u", PATCH), (OTHER, "x", "")]);
    assert_eq!(
        changed_repos(&before, &after)
            .into_iter()
            .collect::<Vec<_>>(),
        [HUB]
    );
}

#[test]
fn lock_specs_are_part_of_the_digest() {
    let scratch = workspace("dx-repo-digest-lock-");
    let lock = |integrity: &str| {
        serde_json::json!({"moduleExtensions": {"@@aspect_rules_js+//npm:extensions.bzl%npm": {
            "general": {"generatedRepoSpecs": {"npm__lodash": {"attributes": {"integrity": integrity}}}}
        }}})
        .to_string()
    };
    write(scratch.path(), "MODULE.bazel.lock", &lock("a")).unwrap();
    let before = digests(scratch.path(), &[(HUB, "u", ""), (OTHER, "x", "")]);
    write(scratch.path(), "MODULE.bazel.lock", &lock("b")).unwrap();
    let after = digests(scratch.path(), &[(HUB, "u", ""), (OTHER, "x", "")]);
    assert_eq!(
        changed_repos(&before, &after)
            .into_iter()
            .collect::<Vec<_>>(),
        [HUB]
    );
}

#[test]
fn bazel_failures_and_empty_listings_are_errors() {
    let scratch = workspace("dx-repo-digest-fail-");
    for output in [FakeQuery::failed("boom"), FakeQuery::ok("")] {
        let query = FakeQuery::new(vec![output]);
        let _error = repo_digests(scratch.path(), &query, &[]).unwrap_err();
    }
    let query = FakeQuery::new(vec![FakeQuery::ok("not json")]);
    let _error = repo_digests(scratch.path(), &query, &[]).unwrap_err();
}

#[test]
fn a_changed_hub_repo_selects_only_its_dependents() {
    let scratch = workspace("dx-repo-select-");
    let workspace = scratch.path();
    let base = digests(workspace, &[(HUB, "u1", ""), (OTHER, "x", "")]);
    let head = digests(workspace, &[(HUB, "u2", ""), (OTHER, "x", "")]);
    let query = FakeQuery::new(vec![graph(&[
        ("//a:lib", &["@@aspect_rules_js++npm+npm__lodash//:pkg"]),
        ("//b:lib", &["@@aspect_rules_js++npm+npm__left-pad//:pkg"]),
    ])]);
    let selection =
        resolve_changed_repos(&base, &head, workspace, &query, &[], &[]).expect("selects");
    assert_eq!(
        selection.targets,
        strings(&["@@aspect_rules_js++npm+npm__lodash//:pkg"])
    );
    assert_eq!(selection.widened.len(), 1);
    assert_eq!(selection.widened[0].repos, [format!("@@{HUB}")]);
}

#[test]
fn no_changed_repo_selects_nothing_and_skips_bazel() {
    let scratch = workspace("dx-repo-select-none-");
    let both = digests(scratch.path(), &[(HUB, "u", "")]);
    let query = FakeQuery::new(Vec::new());
    let selection = resolve_changed_repos(&both, &both.clone(), scratch.path(), &query, &[], &[])
        .expect("selects");
    assert_eq!(selection.targets, Vec::<String>::new());
    assert_eq!(selection.widened, Vec::new());
    assert_eq!(query.calls().len(), 0);
}
