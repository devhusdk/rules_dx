use super::{affected_tests, graph};
use crate::args::TagFilter;
use crate::resolve::rule_graph::RuleGraph;
use dx_testing::cli::{graph_rule as rule, graph_rule_of_kind, strings};

fn coverage_graph() -> RuleGraph {
    graph(&[
        graph_rule_of_kind("//a:unit_test", "rust_test", &[], &["small"]),
        graph_rule_of_kind("//a:opt_out_test", "rust_test", &[], &["no-coverage"]),
        graph_rule_of_kind(
            "//a:collector_test",
            "sh_test",
            &[],
            &["dx-no-coverage-collector"],
        ),
        graph_rule_of_kind("//a:hand_test", "rust_test", &[], &["manual"]),
        graph_rule_of_kind(
            "//a:nested_test",
            "rust_test",
            &[],
            &["no-sandbox", "resources:nested_bazel:1", "network-consumer"],
        ),
        graph_rule_of_kind("//a:near_test", "rust_test", &[], &["no-coverage-ok"]),
    ])
}

fn suite_graph() -> RuleGraph {
    graph(&[
        rule("//a:lib", &["//a:lib.rs"], &[]),
        graph_rule_of_kind("//a:uses_lib", "rust_test", &["//a:lib"], &[]),
        graph_rule_of_kind("//a:manual_lib", "rust_test", &["//a:lib"], &["manual"]),
        graph_rule_of_kind("//a:other", "rust_test", &[], &[]),
        graph_rule_of_kind("//b:far", "sh_test", &[], &[]),
        graph_rule_of_kind("//m:inner", "test_suite", &["//b:far"], &[]),
        graph_rule_of_kind(
            "//m:matrix",
            "test_suite",
            &["//a:uses_lib", "//a:manual_lib", "//a:other", "//m:inner"],
            &[],
        ),
    ])
}

#[test]
fn an_unchanged_suite_selects_only_its_reached_members() {
    let graph = suite_graph();
    assert_eq!(
        affected_tests(&graph, &["//a:lib"]),
        ["//a:manual_lib", "//a:uses_lib"]
    );
    assert_eq!(affected_tests(&graph, &["//b:far"]), ["//b:far"]);
    assert_eq!(
        graph.tests_of(&strings(&["//m:matrix"])),
        ["//a:manual_lib", "//a:other", "//a:uses_lib", "//b:far"]
    );
}

#[test]
fn a_changed_suite_selects_every_member() {
    let graph = suite_graph();
    let every = ["//a:manual_lib", "//a:other", "//a:uses_lib", "//b:far"];
    assert_eq!(affected_tests(&graph, &["//m:matrix"]), every);
    assert_eq!(affected_tests(&graph, &["//m:all"]), every);
    assert_eq!(affected_tests(&graph, &["//a:lib", "//m/..."]), every);
    assert_eq!(affected_tests(&graph, &["//m:inner"]), ["//b:far"]);
}

#[test]
fn a_tag_suite_selects_its_reached_members_and_filters_by_tag_when_changed() {
    let graph = graph(&[
        rule("//a:lib", &["//a:lib.rs"], &[]),
        graph_rule_of_kind("//a:fast", "rust_test", &["//a:lib"], &[]),
        graph_rule_of_kind("//a:flaky", "rust_test", &["//a:lib"], &["flaky"]),
        graph_rule_of_kind("//a:alone", "rust_test", &[], &[]),
        graph_rule_of_kind(
            "//a:stable",
            "test_suite",
            &["//a:alone", "//a:fast", "//a:flaky"],
            &["-flaky"],
        ),
    ]);
    assert_eq!(
        affected_tests(&graph, &["//a:lib"]),
        ["//a:fast", "//a:flaky"]
    );
    assert_eq!(
        graph.affected_tests(&strings(&["//a:lib"]), &strings(&["//a:stable"])),
        ["//a:fast"]
    );
    assert_eq!(
        affected_tests(&graph, &["//a:stable"]),
        ["//a:alone", "//a:fast"]
    );
}

#[test]
fn coverage_split_sends_opted_out_tests_to_the_plain_list() {
    let graph = coverage_graph();
    let tests = strings(&[
        "//a:unit_test",
        "//a:opt_out_test",
        "//a:collector_test",
        "//a:hand_test",
        "//a:nested_test",
        "//a:near_test",
        "//b:unknown_test",
    ]);
    let (coverage, plain) = graph.coverage_split(&tests);
    assert_eq!(
        coverage,
        ["//a:unit_test", "//a:near_test", "//b:unknown_test"]
    );
    assert_eq!(
        plain,
        [
            "//a:opt_out_test",
            "//a:collector_test",
            "//a:hand_test",
            "//a:nested_test"
        ]
    );
}

#[test]
fn admits_any_applies_the_tag_filter_to_known_tests() {
    let graph = coverage_graph();
    let filter =
        TagFilter::from_options(&strings(&["--test_tag_filters=-network-consumer,-audit"]));
    assert!(!graph.admits_any(&strings(&["//a:nested_test"]), &filter));
    assert!(graph.admits_any(&strings(&["//a:nested_test", "//a:opt_out_test"]), &filter));
    assert!(graph.admits_any(&strings(&["//..."]), &filter));
    assert!(!graph.admits_any(&[], &filter));
}

#[test]
fn manual_tests_the_graph_reaches_are_selected() {
    let graph = graph(&[
        graph_rule_of_kind("//a:lib", "rust_library", &["//a:a.rs"], &[]),
        graph_rule_of_kind("//a:hand_test", "rust_test", &["//a:lib"], &["manual"]),
        graph_rule_of_kind("//b:other_test", "rust_test", &["//b:b.rs"], &["manual"]),
    ]);
    let seeds = strings(&["//a:a.rs"]);
    assert_eq!(
        graph.affected_tests(&seeds, &graph.affected(&seeds)),
        ["//a:hand_test"]
    );
}

fn forward_test(name: &str, upstream: &str) -> String {
    serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": name,
            "ruleClass": "_rust_forward_test",
            "ruleInput": [upstream],
            "attribute": [{"name": "upstream", "stringValue": upstream}],
        },
    })
    .to_string()
}

#[test]
fn a_manual_upstream_that_a_selected_test_forwards_is_left_out() {
    let graph = graph(&[
        graph_rule_of_kind("//a:lib", "rust_library", &["//a:a.rs"], &[]),
        graph_rule_of_kind(
            "//a:unit_test_upstream",
            "rust_test",
            &["//a:lib"],
            &["manual"],
        ),
        forward_test("//a:unit_test", "//a:unit_test_upstream"),
        graph_rule_of_kind("//a:hand_test", "rust_test", &["//a:lib"], &["manual"]),
        graph_rule_of_kind("//a:plain_test_upstream", "rust_test", &["//a:lib"], &[]),
        forward_test("//a:plain_test", "//a:plain_test_upstream"),
    ]);
    let seeds = strings(&["//a:a.rs"]);
    assert_eq!(
        graph.affected_tests(&seeds, &graph.affected(&seeds)),
        [
            "//a:hand_test",
            "//a:plain_test",
            "//a:plain_test_upstream",
            "//a:unit_test"
        ]
    );
    assert_eq!(
        graph.tests_of(&strings(&["//a:unit_test_upstream"])),
        ["//a:unit_test_upstream"]
    );
}
