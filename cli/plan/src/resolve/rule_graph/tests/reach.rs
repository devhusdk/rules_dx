use super::{graph, sample};
use crate::resolve::rule_graph::{RuleGraph, Scopes};
use alloc::collections::BTreeSet;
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
fn deployments_are_the_release_dx_deployment_rules_a_seed_reaches() {
    let graph = graph(&[
        graph_rule_of_kind("//app:bin", "rust_binary", &["//app:main.rs"], &[]),
        graph_rule_of_kind("//app:deploy", "deployment", &["//app:bin"], &["release"]),
        graph_rule_of_kind("//app:staging", "deployment", &["//app:bin"], &[]),
        graph_rule_of_kind(
            "//app:prerelease",
            "deployment",
            &["//app:bin"],
            &["prerelease"],
        ),
        graph_rule_of_kind(
            "//app:notes",
            "deployment",
            &["//app:bin"],
            &["release-notes"],
        ),
        graph_rule_of_kind("//other:deploy", "deployment", &["//other:x"], &[]),
    ]);
    assert_eq!(
        graph.deployments(&strings(&["//app:main.rs"])),
        ["//app:deploy"]
    );
    assert_eq!(graph.deployments(&strings(&["//..."])), ["//app:deploy"]);
    assert_eq!(graph.deployments(&[]), Vec::<String>::new());
}

#[test]
fn reached_of_kind_walks_from_seeds_to_rules_of_the_kind() {
    let graph = shard_graph();
    let seeds = strings(&["//gen:schema"]);
    assert_eq!(
        graph.reached_of_kind(&seeds, |kind| kind == "rust_binary"),
        ["//gen:bin"]
    );
    assert_eq!(
        graph
            .reached_of_kind(&seeds, |kind| kind == "toolchain")
            .len(),
        0
    );
    assert_eq!(
        graph
            .reached_of_kind(&[], |kind| kind == "rust_binary")
            .len(),
        0
    );
}

#[test]
fn readers_of_a_setting_leave_out_rules_named_like_patterns() {
    let graph = graph(&[
        rule(
            "//config:policy_subject",
            &["@@rules_dx+//config:workspace"],
            &[],
        ),
        rule("//config:policy_test", &["//config:policy_subject"], &[]),
        rule("//config:all", &["//config:policy_test"], &[]),
        rule("//config:toolchains_on", &[], &[]),
    ]);
    assert_eq!(
        graph.readers_of(&strings(&["@rules_dx//config:workspace"])),
        ["//config:policy_subject", "//config:policy_test"]
    );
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
        graph.reach(Scopes::from(&strings(&["//b:leaf"]))),
        HashSet::from(["//b:leaf"])
    );
    let users_of_lib = HashSet::from(["//a:lib", "//a:t", "//c:t"]);
    assert_eq!(
        graph.reach(Scopes::from(&strings(&["//a:lib"]))),
        users_of_lib
    );
    assert_eq!(
        graph.reach(Scopes::from(&strings(&["//a:all"]))),
        users_of_lib
    );
    assert_eq!(
        graph.reach(Scopes::from(&strings(&["//a/..."]))),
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
    assert_eq!(
        graph.reached_rules_of_kind(&seeds, |kind| kind == "toolchain"),
        ["//a:tc"]
    );
    assert_eq!(
        graph.affected(&seeds),
        ["//a:all", "//a:lib", "//a:t", "//a:tc"]
    );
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
        graph.affected(&strings(&["//a:a.txt"])),
        ["//a:lib", "//a:t", "//b:t", "//c:m", "//c:t"]
    );
    assert!(
        graph
            .affected(&strings(&["//d:lone"]))
            .contains(&"//d:lone".to_owned())
    );
}

#[test]
fn external_input_seeds_select_their_users_and_rdeps() {
    let full = sample();
    let mut external: Vec<&str> = full.external_inputs().collect();
    external.sort_unstable();
    assert_eq!(external, ["@@android+sdk//:core", "@@ruby+x//:ruby"]);
    assert_eq!(full.affected(&strings(&["@@ruby+x//:ruby"])), ["//b:t"]);
    let small = graph(&[
        rule("//a:lib", &["@@x+//:y"], &[]),
        rule("//a:t", &["//a:lib"], &[]),
        rule("//b:t", &["//b:b.txt"], &[]),
    ]);
    assert_eq!(
        small.affected(&strings(&["@@x+//:y"])),
        ["//a:lib", "//a:t"]
    );
}

#[test]
fn manual_rules_the_graph_reaches_are_affected() {
    let graph = sample();
    let affected = graph.affected(&strings(&["//a:lib"]));
    assert!(affected.contains(&"//c:m".to_owned()), "{affected:?}");
    assert!(affected.contains(&"//c:t".to_owned()), "{affected:?}");
    assert!(affected.contains(&"//a:t".to_owned()), "{affected:?}");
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
        graph.affected(&strings(&["//tools:gen.py"])),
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
        graph.affected(&strings(&["//app:in.txt"])),
        ["//app:fg", "//app:g", "//app:t"]
    );
}

#[test]
fn chains_walk_the_shortest_path_from_a_seed_to_each_target() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.txt"], &[]),
        rule("//b:mid", &["//a:lib"], &[]),
        rule("//c:t", &["//b:mid", "//a:lib"], &[]),
        rule("//d:far", &["//c:t"], &[]),
        rule("//e:other", &["//e:e.txt"], &[]),
    ]);
    let chains = graph.chains(
        &strings(&["//a:a.txt"]),
        &strings(&["//a:lib", "//c:t", "//d:far", "//e:other"]),
    );
    assert_eq!(chains["//a:lib"].path, strings(&["//a:a.txt", "//a:lib"]));
    assert_eq!(
        chains["//c:t"].path,
        strings(&["//a:a.txt", "//a:lib", "//c:t"])
    );
    assert_eq!(
        chains["//d:far"].path,
        strings(&["//a:a.txt", "//a:lib", "//c:t", "//d:far"])
    );
    assert_eq!(chains["//d:far"].origin, "//a:a.txt");
    assert!(!chains.contains_key("//e:other"));
}

#[test]
fn chains_start_at_the_rules_a_pattern_selects() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.txt"], &[]),
        rule("//b:t", &["//a:lib"], &[]),
    ]);
    let chains = graph.chains(&strings(&["//a:all"]), &strings(&["//a:lib", "//b:t"]));
    assert_eq!(chains["//a:lib"].path, strings(&["//a:lib"]));
    assert_eq!(chains["//b:t"].path, strings(&["//a:lib", "//b:t"]));
    assert_eq!(chains["//b:t"].origin, "//a:all");
}

#[test]
fn exact_scopes_take_a_rule_named_like_a_pattern_as_that_rule() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.txt"], &[]),
        graph_rule_of_kind("//a:all", "test_suite", &["//a:t"], &[]),
        graph_rule_of_kind("//a:t", "sh_test", &["//a:lib"], &[]),
        rule("//b:bin", &["//a:lib"], &[]),
        rule("//c:uses_suite", &["//a:all"], &[]),
    ]);
    let targets = strings(&["//a:all"]);
    let exact = BTreeSet::from(["//a:all".to_owned()]);
    let named = Scopes::new(&targets, &exact);
    assert_eq!(graph.affected(named), ["//a:all", "//c:uses_suite"]);
    assert_eq!(graph.own_sources(named), ["//a:all"]);
    assert_eq!(graph.chains(named, &strings(&["//a:lib"])).len(), 0);
    assert_eq!(
        graph.chains(named, &strings(&["//c:uses_suite"]))["//c:uses_suite"].origin,
        "//a:all"
    );
    assert_eq!(
        graph.affected(&targets),
        ["//a:all", "//a:lib", "//a:t", "//b:bin", "//c:uses_suite"]
    );
}

#[test]
fn toolchains_among_reached_rules_are_the_toolchains_the_seeds_reach() {
    let graph = graph(&[
        graph_rule_of_kind("//tc:impl", "cc_toolchain", &["//tc:wrapper.sh"], &[]),
        graph_rule_of_kind("//tc:linux", "toolchain", &["//tc:impl"], &[]),
        graph_rule_of_kind("//tc:other", "toolchain", &["//tc:unrelated"], &[]),
        graph_rule_of_kind("//app:bin", "cc_binary", &["//tc:linux"], &[]),
    ]);
    let seeds = strings(&["//tc:wrapper.sh"]);
    let reached = graph.reached_rules(&seeds);
    let among: Vec<&String> = graph.of_kind(&reached, "toolchain").collect();
    assert_eq!(among, ["//tc:linux"]);
    assert_eq!(
        graph.reached_of_kind(&seeds, |kind| kind == "toolchain"),
        ["//tc:linux"]
    );
}
