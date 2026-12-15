use super::graph;
use crate::resolve::rule_graph::apparent_repo_matches;
use crate::resolve::rule_graph::scope::matches_scope;
use alloc::collections::BTreeSet;
use dx_testing::cli::{graph_rule as rule, strings};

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
fn declared_by_finds_named_and_generated_labels() {
    let generated = serde_json::json!({"type": "RULE", "rule": {
        "name": "//:node_modules/pkg",
        "attribute": [{"name": "generator_name", "stringValue": "node_modules"}],
    }})
    .to_string();
    let graph = graph(&[
        rule("//:schema", &["//:schema.json"], &[]),
        rule("//:schema_test", &["//:schema"], &[]),
        generated,
        rule("//:user", &["//:node_modules/pkg", "//:gone_bin"], &[]),
        rule("//sub:schema", &[], &[]),
    ]);
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(graph.declared_by("", &names(&["schema"])), ["//:schema"]);
    assert_eq!(
        graph.declared_by("", &names(&["node_modules"])),
        ["//:node_modules/pkg"]
    );
    assert_eq!(
        graph.declared_by("", &names(&["gone"])),
        Vec::<String>::new()
    );
    assert_eq!(
        graph.declared_by("sub", &names(&["absent"])),
        Vec::<String>::new()
    );
}

#[test]
fn top_level_drops_rules_another_selected_rule_uses() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.py"], &[]),
        rule("//a:mid", &["//a:lib"], &[]),
        rule("//a:bin", &["//a:mid"], &[]),
    ]);
    assert_eq!(graph.top_level(&strings(&["//a/..."])), ["//a:bin"]);
    assert_eq!(
        graph.top_level(&strings(&["//a:lib", "//a:mid"])),
        ["//a:mid"]
    );
}

#[test]
fn top_level_keeps_independent_rules() {
    let graph = graph(&[
        rule("//a:one", &["//a:one.py"], &[]),
        rule("//a:two", &["//a:two.py"], &[]),
    ]);
    assert_eq!(
        graph.top_level(&strings(&["//a:all"])),
        ["//a:one", "//a:two"]
    );
}

#[test]
fn buildable_drops_manual_rules_unless_named_but_keeps_opt_in_rules() {
    let graph = graph(&[
        rule("//a:lib", &[], &[]),
        rule("//a:hand", &["//a:lib"], &["manual"]),
        rule("//a:all_hosts", &["//a:lib"], &["dx-clippy-all-hosts"]),
    ]);
    let reached = graph.affected(&strings(&["//a:lib"]));
    assert_eq!(
        graph.buildable(reached.clone(), &strings(&["//a:lib"])),
        ["//a:all_hosts", "//a:lib"]
    );
    assert_eq!(
        graph.buildable(reached, &strings(&["//a:hand"])),
        ["//a:all_hosts", "//a:hand", "//a:lib"]
    );
}

#[test]
fn inputs_in_lists_the_main_repo_inputs_of_every_named_package() {
    let graph = graph(&[
        rule("//a:lib", &["//a:lib.rs", "//b:gen", "@@r+//a:x"], &[]),
        rule("//b:gen", &["//b/c:tool", "//b:in.txt"], &[]),
        rule("//d:bin", &["//d:main.rs"], &[]),
    ]);
    assert_eq!(
        graph.inputs_in(&BTreeSet::from(["a", "b"])),
        ["//a:lib.rs", "//b:gen", "//b:in.txt"]
    );
    assert_eq!(graph.inputs_in(&BTreeSet::new()), Vec::<String>::new());
}

#[test]
fn still_selects_drops_manual_rules_but_keeps_opt_in_rules() {
    let graph = graph(&[
        rule("//a:lib", &[], &[]),
        rule("//a:hand", &["//a:lib"], &["manual"]),
        rule("//a:all_hosts", &["//a:lib"], &["dx-clippy-all-hosts"]),
    ]);
    assert!(graph.still_selects("//a:lib"));
    assert!(graph.still_selects("//a:all_hosts"));
    assert!(!graph.still_selects("//a:hand"));
    assert!(!graph.still_selects("//a:gone"));
}

#[test]
fn top_level_drops_manual_rules_unless_named() {
    let graph = graph(&[
        rule("//a:one", &[], &[]),
        rule("//a:hand", &[], &["manual"]),
    ]);
    assert_eq!(graph.top_level(&strings(&["//a/..."])), ["//a:one"]);
    assert_eq!(
        graph.top_level(&strings(&["//a/...", "//a:hand"])),
        ["//a:hand", "//a:one"]
    );
}

#[test]
fn opt_in_all_hosts_lint_rules_are_affected_but_top_level_only_when_named() {
    let graph = graph(&[
        rule("//a:lib", &[], &[]),
        rule("//a:lib_lint_test", &["//a:lib"], &[]),
        rule(
            "//a:lib_linux_arm64_lint_test",
            &["//a:lib"],
            &["dx-clippy-all-hosts"],
        ),
    ]);
    assert_eq!(
        graph.affected(&strings(&["//a:lib"])),
        [
            "//a:lib",
            "//a:lib_lint_test",
            "//a:lib_linux_arm64_lint_test"
        ]
    );
    assert_eq!(
        graph.top_level(&strings(&["//a/...", "//a:lib_linux_arm64_lint_test"])),
        ["//a:lib_lint_test", "//a:lib_linux_arm64_lint_test"]
    );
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
