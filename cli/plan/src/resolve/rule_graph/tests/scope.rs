use super::graph;
use crate::resolve::rule_graph::scope::{apparent_repo_matches, matches_scope};
use dx_testing::cli::graph_rule as rule;

#[test]
fn scopes_match_by_repo_package_and_name() {
    for (scope, label) in [
        ("//p:n", "//p:n"),
        ("//...", "//p/q:n"),
        ("//...", "//:n"),
        ("//p/...", "//p:n"),
        ("//p/...", "//p/q:n"),
        ("//p:all", "//p:n"),
        ("//p:*", "//p:n"),
        ("@@r+//...", "@@r+//p:n"),
        ("@@r+//p:all", "@@r+//p:n"),
        ("@r//p/...", "@r//p/q:n"),
    ] {
        assert!(matches_scope(scope, label), "{scope} {label}");
    }
    for (scope, label) in [
        ("//p:n", "//p:m"),
        ("//...", "@@r+//p:n"),
        ("@@r+//...", "//p:n"),
        ("@r//...", "@@r+//p:n"),
        ("//p/...", "//pq:n"),
        ("//p:all", "//p/q:n"),
        ("//p:all", "@@r+//p:n"),
        (":all", "//p:n"),
        ("//p/...:x", "//p:x"),
    ] {
        assert!(!matches_scope(scope, label), "{scope} {label}");
    }
}

#[test]
fn main_repo_input_paths_map_labels_to_workspace_paths() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.rs", "//a/sub:b.rs", "//:root.rs"], &[]),
        rule(
            "//c:m",
            &["@@ext+x//:ruby", "@//d:d.rs", "//c:sel_arm.rs"],
            &["manual"],
        ),
    ]);
    let paths = graph.main_repo_input_paths();
    for want in ["a/a.rs", "a/sub/b.rs", "root.rs", "c/sel_arm.rs"] {
        assert!(paths.contains(want), "{want}: {paths:?}");
    }
    assert!(
        !paths
            .iter()
            .any(|path| path.contains("ruby") || path.contains("d.rs"))
    );
}

#[test]
fn apparent_repo_matches_name_forms_only() {
    for repo in ["repo", "repo+", "x+repo", "y++x+repo"] {
        assert!(apparent_repo_matches(repo, "repo"), "{repo}");
    }
    for repo in ["myrepo+", "repo1", "x+repo+", "repo~x", "x~repo"] {
        assert!(!apparent_repo_matches(repo, "repo"), "{repo}");
    }
}
