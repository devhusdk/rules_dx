use crate::resolve::rule_graph::RuleGraph;
use crate::resolve::{FakeQuery, PersistentGraphQuery};
use dx_testing::cli::{graph_rule_of_kind, strings};

const PROBE: &str = "@dx_consumer_entry//:consumer_dx_probe";

const QT_MOC: &str = "@dx_qt//:moc";

const QTBASE_MOC: &str = "@@+qt+dx_qt_linux_x86_64_qtbase//:moc";

const LAUNCHER: &str = "@qt_launcher//:launcher";

const COMPLETION: &str = "@dx_consumer_completion//:argv.txt";

fn generating(name: &str, inputs: &[&str], output: &str) -> String {
    serde_json::json!({
        "type": "RULE",
        "rule": {"name": name, "ruleInput": inputs, "ruleOutput": [output]},
    })
    .to_string()
}

fn answers() -> FakeQuery {
    FakeQuery::new(vec![FakeQuery::graph(&[
        graph_rule_of_kind("//cli/cli:dx", "rust_binary", &["//cli/cli:main.rs"], &[]),
        graph_rule_of_kind(
            "//cli/launcher:exec_launcher",
            "rust_binary",
            &["//cli/launcher:main.rs"],
            &[],
        ),
        graph_rule_of_kind("//entry:consumer_test", "sh_test", &[PROBE], &[]),
        graph_rule_of_kind("//qt/tests:moc_test", "sh_test", &[QT_MOC], &[]),
        graph_rule_of_kind("//entry:completion_test", "sh_test", &[COMPLETION], &[]),
        graph_rule_of_kind("//other:tool_test", "sh_test", &["@rules_x//:tool"], &[]),
        graph_rule_of_kind(PROBE, "sh_binary", &["//cli/cli:dx"], &[]),
        graph_rule_of_kind(QT_MOC, "alias", &[QTBASE_MOC], &[]),
        graph_rule_of_kind(QTBASE_MOC, "qt_tool", &[LAUNCHER, "@@rules_x+//:lib"], &[]),
        graph_rule_of_kind(LAUNCHER, "alias", &["//cli/launcher:exec_launcher"], &[]),
        generating(
            "@dx_consumer_completion//:probe",
            &["//cli/cli:dx"],
            COMPLETION,
        ),
    ])])
}

fn tests_of(graph: &RuleGraph, changed: &str) -> Vec<String> {
    let seeds = strings(&[changed]);
    graph.affected_tests(&seeds, &graph.affected(&seeds))
}

#[test]
fn a_main_test_behind_an_external_repo_that_depends_back_on_a_changed_main_target_is_selected() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-back-edges-");
    dx_test_scratch::write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n")
        .expect("MODULE.bazel");
    let fake = answers();
    let load =
        || RuleGraph::load(scratch.path(), &PersistentGraphQuery::new(&fake), &[]).expect("graph");
    let graph = load();
    assert_eq!(
        tests_of(&graph, "//cli/cli:main.rs"),
        ["//entry:completion_test", "//entry:consumer_test"]
    );
    assert_eq!(
        tests_of(&graph, "//cli/launcher:main.rs"),
        ["//qt/tests:moc_test"]
    );
    assert_eq!(
        fake.expressions(),
        ["let graph = deps(//...) in kind('rule', $graph) + buildfiles($graph)"],
        "one query returns the main rules and their external closure"
    );
    let calls = fake.calls().len();
    let warm = load();
    assert_eq!(
        fake.calls().len(),
        calls,
        "a warm load reads one cache entry"
    );
    assert_eq!(
        tests_of(&warm, "//cli/launcher:main.rs"),
        ["//qt/tests:moc_test"]
    );
}

const TSC: &str = "@@aspect_rules_js++npm+npm_typescript//:tsc_worker";

const TSC_BIN: &str = "@@aspect_rules_js++npm+npm_typescript//:tsc_bin";

const TEMPLATE: &str = "@@aspect_rules_js+//js/private:js_binary.cjs.tpl";

fn chain() -> FakeQuery {
    FakeQuery::new(vec![FakeQuery::graph(&[
        graph_rule_of_kind("//web:typecheck_test", "ts_test", &[TSC], &[]),
        graph_rule_of_kind("//web:unit_test", "sh_test", &["//web:unit.sh"], &[]),
        graph_rule_of_kind(
            TSC,
            "js_binary",
            &[
                "@@aspect_rules_js++npm+npm_typescript//:tsc_bin.js",
                "@@aspect_rules_js++npm+npm_typescript//:package/README.md",
            ],
            &[],
        ),
        generating(
            TSC_BIN,
            &[
                TEMPLATE,
                "@@aspect_rules_js++npm+npm_typescript//:package/bin/tsc",
            ],
            "@@aspect_rules_js++npm+npm_typescript//:tsc_bin.js",
        ),
    ])])
}

#[test]
fn a_main_test_that_reaches_a_repo_only_through_other_external_repos_is_selected() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-external-chain-");
    dx_test_scratch::write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n")
        .expect("MODULE.bazel");
    let fake = chain();
    let load =
        || RuleGraph::load(scratch.path(), &PersistentGraphQuery::new(&fake), &[]).expect("graph");
    let graph = load();
    assert_eq!(tests_of(&graph, TEMPLATE), ["//web:typecheck_test"]);
    let warm = load();
    assert_eq!(fake.calls().len(), 1, "a warm load reads one cache entry");
    assert_eq!(tests_of(&warm, TEMPLATE), ["//web:typecheck_test"]);
}
