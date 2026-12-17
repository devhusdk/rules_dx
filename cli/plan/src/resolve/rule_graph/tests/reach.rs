use super::{graph, sample};
use crate::resolve::rule_graph::RuleGraph;
use dx_testing::cli::{graph_rule as rule, graph_rule_of_kind, strings};
use std::collections::HashSet;

fn shard_graph() -> RuleGraph {
    graph(&[
        graph_rule_of_kind(
            "//gen:schema",
            "proto_library",
            &["//gen:schema.proto"],
            &[],
        ),
        graph_rule_of_kind(
            "//gen:schema_rs",
            "rust_prost_library",
            &["//gen:schema"],
            &[],
        ),
        graph_rule_of_kind("//gen:capnp", "capnproto_library", &["//gen:schema"], &[]),
        graph_rule_of_kind(
            "//gen:held",
            "capnproto_cc_library",
            &["//gen:capnp"],
            &["manual"],
        ),
        graph_rule_of_kind("//gen:bin", "rust_binary", &["//gen:schema_rs"], &[]),
        rule("//gen:untyped_shard", &["//gen:schema"], &[]),
        graph_rule_of_kind(
            "//ext:shard",
            "rust_prost_library",
            &["@@repo+//pkg:schema"],
            &[],
        ),
    ])
}

#[test]
fn reach_finds_plain_label_seeds_and_expands_patterns() {
    let graph = graph(&[
        rule("//a:lib", &[], &[]),
        rule("//a:t", &["//a:lib"], &[]),
        rule("//a/sub:x", &[], &[]),
        rule("//b:leaf", &[], &[]),
        rule("//c:t", &["//a:t"], &[]),
    ]);
    assert_eq!(
        graph.reach(&strings(&["//b:leaf"])),
        HashSet::from(["//b:leaf"])
    );
    let users_of_lib = HashSet::from(["//a:lib", "//a:t", "//c:t"]);
    assert_eq!(graph.reach(&strings(&["//a:lib"])), users_of_lib);
    assert_eq!(graph.reach(&strings(&["//a:all"])), users_of_lib);
    assert_eq!(
        graph.reach(&strings(&["//a/..."])),
        HashSet::from(["//a:lib", "//a:t", "//a/sub:x", "//c:t"])
    );
}

#[test]
fn reached_rules_take_a_rule_named_like_a_pattern_as_that_rule() {
    let graph = graph(&[
        rule("//a:lib", &[], &[]),
        graph_rule_of_kind("//a:all", "test_suite", &["//a:t"], &[]),
        rule("//a:t", &["//a:lib"], &[]),
        graph_rule_of_kind("//a:tc", "toolchain", &["//a:all"], &[]),
    ]);
    let seeds = strings(&["//a:all"]);
    assert_eq!(graph.reached_rules(&seeds), ["//a:all", "//a:tc"]);
}

#[test]
fn shards_are_found_through_a_transitive_chain() {
    let graph = shard_graph();
    let shards = graph.dependents_of_kind("//gen:schema", dx_codegen::is_library_kind);
    assert!(shards.contains(&"//gen:held".to_owned()), "{shards:?}");
    assert_eq!(
        graph.dependents_of_kind("//gen:capnp", dx_codegen::is_library_kind),
        ["//gen:held"]
    );
}

#[test]
fn manual_shards_are_kept() {
    let graph = shard_graph();
    assert_eq!(
        graph.dependents_of_kind("//gen:schema", dx_codegen::is_library_kind),
        ["//gen:held", "//gen:schema_rs"]
    );
}

#[test]
fn non_shard_dependents_are_dropped() {
    let graph = shard_graph();
    let shards = graph.dependents_of_kind("//gen:schema", dx_codegen::is_library_kind);
    for dropped in ["//gen:schema", "//gen:capnp", "//gen:bin"] {
        assert!(
            !shards.contains(&dropped.to_owned()),
            "{dropped}: {shards:?}"
        );
    }
    assert_eq!(
        graph.dependents_of_kind("//gen:schema", |kind| kind == "rust_binary"),
        ["//gen:bin"]
    );
}

#[test]
fn apparent_repo_seeds_reach_canonical_inputs() {
    let graph = shard_graph();
    for label in ["@repo//pkg:schema", "@@repo+//pkg:schema"] {
        assert_eq!(
            graph.dependents_of_kind(label, dx_codegen::is_library_kind),
            ["//ext:shard"],
            "{label}"
        );
    }
    for label in ["@//gen:capnp", "@@//gen:capnp"] {
        assert_eq!(
            graph.dependents_of_kind(label, dx_codegen::is_library_kind),
            ["//gen:held"],
            "{label}"
        );
    }
    assert_eq!(
        graph
            .dependents_of_kind("@other//pkg:schema", dx_codegen::is_library_kind)
            .len(),
        0
    );
}

#[test]
fn unknown_labels_have_no_shards() {
    let graph = shard_graph();
    assert_eq!(
        graph
            .dependents_of_kind("//gone:schema", dx_codegen::is_library_kind)
            .len(),
        0
    );
}

#[test]
fn rules_without_a_rule_class_are_never_shards() {
    let graph = shard_graph();
    let shards = graph.dependents_of_kind("//gen:schema", |_| true);
    assert!(
        !shards.contains(&"//gen:untyped_shard".to_owned()),
        "{shards:?}"
    );
    assert!(shards.contains(&"//gen:schema_rs".to_owned()), "{shards:?}");
}

#[test]
fn external_repos_in_the_inputs_are_never_followed() {
    let graph = sample();
    assert_eq!(
        graph.reached_rules(&strings(&["//a:a.txt"])),
        ["//a:lib", "//a:t", "//b:t", "//c:m", "//c:t"]
    );
    assert!(
        graph
            .reached_rules(&strings(&["//d:lone"]))
            .contains(&"//d:lone".to_owned())
    );
}

#[test]
fn external_input_seeds_select_their_users_and_rdeps() {
    let full = sample();
    let mut external: Vec<&str> = full.external_inputs().collect();
    external.sort_unstable();
    assert_eq!(external, ["@@android+sdk//:core", "@@ruby+x//:ruby"]);
    assert_eq!(
        full.reached_rules(&strings(&["@@ruby+x//:ruby"])),
        ["//b:t"]
    );
    let small = graph(&[
        rule("//a:lib", &["@@x+//:y"], &[]),
        rule("//a:t", &["//a:lib"], &[]),
        rule("//b:t", &["//b:b.txt"], &[]),
    ]);
    assert_eq!(
        small.reached_rules(&strings(&["@@x+//:y"])),
        ["//a:lib", "//a:t"]
    );
}

#[test]
fn manual_rules_the_graph_reaches_are_reached() {
    let graph = sample();
    let reached = graph.reached_rules(&strings(&["//a:lib"]));
    assert!(reached.contains(&"//c:m".to_owned()), "{reached:?}");
    assert!(reached.contains(&"//c:t".to_owned()), "{reached:?}");
    assert!(reached.contains(&"//a:t".to_owned()), "{reached:?}");
}

#[test]
fn tool_and_implicit_inputs_select_their_users() {
    let graph = graph(&[
        rule("//tools:gen", &["//tools:gen.py"], &[]),
        rule("//app:g", &["//tools:gen"], &[]),
        rule(
            "//app:r",
            &["//app:r.txt", "@@bazel_tools//tools/cpp:toolchain"],
            &[],
        ),
    ]);
    assert_eq!(
        graph.reached_rules(&strings(&["//tools:gen.py"])),
        ["//app:g", "//tools:gen"]
    );
}

#[test]
fn output_files_link_their_generating_rule_to_consumers() {
    let produced = serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": "//app:g",
            "ruleInput": ["//app:in.txt"],
            "ruleOutput": ["//app:g.txt"],
        }
    })
    .to_string();
    let graph = graph(&[
        produced,
        rule("//app:fg", &["//app:g.txt"], &[]),
        rule("//app:t", &["//app:fg"], &[]),
    ]);
    assert_eq!(
        graph.reached_rules(&strings(&["//app:in.txt"])),
        ["//app:fg", "//app:g", "//app:t"]
    );
}
