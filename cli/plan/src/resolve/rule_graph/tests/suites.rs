use super::{graph, reached_tests};
use crate::resolve::rule_graph::RuleGraph;
use dx_testing::cli::{graph_rule as rule, graph_rule_of_kind, strings};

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
fn a_suite_expands_to_every_member() {
    let graph = suite_graph();
    assert_eq!(
        graph.tests_of(&strings(&["//m:matrix"])),
        ["//a:manual_lib", "//a:other", "//a:uses_lib", "//b:far"]
    );
    assert_eq!(graph.tests_of(&strings(&["//m:inner"])), ["//b:far"]);
}

#[test]
fn a_tag_suite_filters_its_members_by_tag() {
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
        graph.tests_of(&strings(&["//a:stable"])),
        ["//a:alone", "//a:fast"]
    );
}

#[test]
fn manual_tests_the_graph_reaches_are_selected() {
    let graph = graph(&[
        graph_rule_of_kind("//a:lib", "rust_library", &["//a:a.rs"], &[]),
        graph_rule_of_kind("//a:hand_test", "rust_test", &["//a:lib"], &["manual"]),
        graph_rule_of_kind("//b:other_test", "rust_test", &["//b:b.rs"], &["manual"]),
    ]);
    assert_eq!(reached_tests(&graph, &["//a:a.rs"]), ["//a:hand_test"]);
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
    assert_eq!(
        reached_tests(&graph, &["//a:a.rs"]),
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
