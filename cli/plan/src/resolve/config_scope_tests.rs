use super::*;
use crate::resolve::types::KEEP_GOING_PARTIAL;
use crate::resolve::{NeverQuery, QueryResult};
use core::cell::RefCell;
use dx_test_scratch::write_settled as write;
use dx_testing::cli::strings;
use std::fs;
use std::io;

#[derive(Clone)]
enum Node {
    Generated,
    Rule(&'static str, Vec<String>),
    Source,
}

struct GraphQuery {
    broken: RefCell<BTreeSet<String>>,
    nodes: RefCell<BTreeMap<String, Node>>,
    runs: RefCell<Vec<String>>,
}

impl GraphQuery {
    fn new() -> Self {
        let rule = |class: &'static str, inputs: &[&str]| Node::Rule(class, strings(inputs));
        let nodes = [
            (
                "//app:lib",
                rule(
                    "rust_library",
                    &[
                        "//app:lib.rs",
                        "//shared:files",
                        "//app:gen",
                        "//app:tool",
                        "@ext//:x",
                    ],
                ),
            ),
            (
                "//app:tool",
                rule("alias", &["//app:bin.rs", "//app:nested"]),
            ),
            ("//app:nested", rule("filegroup", &["//app:deep.txt"])),
            ("//app:gen", rule("genrule", &["//app:gen.in"])),
            ("//app:gen.out", Node::Generated),
            (
                "//shared:files",
                rule("filegroup", &["//shared:a.json", "//shared:inner"]),
            ),
            ("//shared:inner", rule("filegroup", &["//shared:b.json"])),
            (
                "//other:lib",
                rule(
                    "py_library",
                    &["//other:a.py", "//app:lib", "//app:gen.out"],
                ),
            ),
            ("//app:lib.rs", Node::Source),
            ("//app:bin.rs", Node::Source),
            ("//app:deep.txt", Node::Source),
            ("//app:gen.in", Node::Source),
            ("//shared:a.json", Node::Source),
            ("//shared:b.json", Node::Source),
            ("//other:a.py", Node::Source),
        ];
        Self {
            broken: RefCell::new(BTreeSet::new()),
            nodes: RefCell::new(
                nodes
                    .into_iter()
                    .map(|(name, node)| (name.to_owned(), node))
                    .collect(),
            ),
            runs: RefCell::new(Vec::new()),
        }
    }

    fn answer(&self, expression: &str) -> String {
        let nodes = self.nodes.borrow();
        let broken = self.broken.borrow();
        let named = expression
            .split('"')
            .skip(1)
            .step_by(2)
            .flat_map(|scope| expand(&nodes, scope))
            .filter(|(label, _)| !broken.contains(*label));
        let lines: Vec<String> = if expression.starts_with("kind('source file'") {
            named
                .filter(|(_, node)| matches!(node, Node::Source))
                .map(|(label, _)| label.to_owned())
                .collect()
        } else {
            let forwarding_only = expression.starts_with("kind(");
            named
                .filter_map(|(label, node)| match node {
                    Node::Rule(class, inputs)
                        if !forwarding_only || FORWARDING_CLASSES.contains(class) =>
                    {
                        Some(serde_json::json!({
                            "type": "RULE",
                            "rule": {"name": label, "ruleClass": class, "ruleInput": inputs},
                        }))
                    }
                    Node::Source if !forwarding_only => Some(
                        serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": label}}),
                    ),
                    Node::Generated if !forwarding_only => Some(
                        serde_json::json!({"type": "GENERATED_FILE", "generatedFile": {"name": label}}),
                    ),
                    Node::Rule(..) | Node::Source | Node::Generated => None,
                })
                .map(|record| record.to_string())
                .collect()
        };
        lines.join("\n")
    }

    fn take_runs(&self) -> Vec<String> {
        self.runs.take()
    }
}

impl QueryRunner for GraphQuery {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let file = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
            .ok_or_else(|| io::Error::other("no query file"))?;
        let expression = fs::read_to_string(file)?;
        self.runs.borrow_mut().push(expression.clone());
        let fails = self
            .broken
            .borrow()
            .iter()
            .any(|label| expression.contains(&format!("\"{label}\"")));
        Ok(QueryResult {
            code: Some(if fails { KEEP_GOING_PARTIAL } else { 0i32 }),
            stderr: Vec::new(),
            stdout: self.answer(&expression).into_bytes(),
        })
    }
}

fn expand<'graph>(
    nodes: &'graph BTreeMap<String, Node>,
    scope: &str,
) -> Vec<(&'graph str, &'graph Node)> {
    let tree = scope.strip_suffix("/...");
    nodes
        .iter()
        .filter(|(name, node)| match tree {
            Some(tree) => {
                matches!(node, Node::Rule(..))
                    && name
                        .split_once(':')
                        .is_some_and(|(package, _)| package == tree)
            }
            None => name.as_str() == scope,
        })
        .map(|(name, node)| (name.as_str(), node))
        .collect()
}

fn workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-config-scope-sources-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "app/BUILD.bazel", "").unwrap();
    scratch
}

fn widened(scopes: &[String], root: &Path, runner: &dyn QueryRunner) -> Vec<String> {
    ScopedSources::default()
        .widen(scopes, root, runner, &[])
        .expect("scoped sources")
}

fn widen(
    memo: &mut ScopedSources,
    scopes: &[String],
    root: &Path,
    runner: &dyn QueryRunner,
) -> Vec<String> {
    memo.widen(scopes, root, runner, &[])
        .expect("scoped sources")
}

const UNIVERSE: [&str; 7] = [
    "//app:lib",
    "//app:tool",
    "//app:gen",
    "//app:gen.out",
    "//app:nested",
    "//shared:files",
    "//other:lib",
];

#[test]
fn a_scope_widens_to_the_local_sources_its_forwarding_rules_reach() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    assert_eq!(
        widened(&strings(&["//app:gen"]), root, &graph),
        strings(&["//app:gen", "//app:gen.in"])
    );
    let tree = widened(&strings(&["//app/..."]), root, &graph);
    for source in ["//app:lib.rs", "//app:deep.txt", "//shared:a.json"] {
        assert!(tree.contains(&source.to_owned()), "{source}: {tree:?}");
    }
    assert!(!tree.iter().any(|label| label.starts_with('@')), "{tree:?}");
}

#[test]
fn every_run_asks_bazel_and_sees_its_current_graph() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let scope = strings(&["//app:gen"]);
    let before = widened(&scope, root, &graph);
    assert_ne!(graph.take_runs(), Vec::<String>::new());
    if let Some(Node::Rule(_, inputs)) = graph.nodes.borrow_mut().get_mut("//app:gen") {
        inputs.push("//app:added.in".to_owned());
    }
    drop(
        graph
            .nodes
            .borrow_mut()
            .insert("//app:added.in".to_owned(), Node::Source),
    );
    let after = widened(&scope, root, &graph);
    assert_ne!(graph.take_runs(), Vec::<String>::new());
    assert!(!before.contains(&"//app:added.in".to_owned()), "{before:?}");
    assert!(after.contains(&"//app:added.in".to_owned()), "{after:?}");
}

#[test]
fn every_subset_of_a_scope_the_run_queried_answers_as_a_fresh_query_would() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let universe = strings(&UNIVERSE);
    let mut memo = ScopedSources::default();
    let all = widen(&mut memo, &universe, root, &graph);
    drop(graph.take_runs());
    for mask in 1..(1u32 << universe.len()) {
        let subset: Vec<String> = universe
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1u32 << bit) != 0)
            .map(|(_, label)| label.clone())
            .collect();
        let fresh = widened(&subset, root, &graph);
        drop(graph.take_runs());
        let known = widen(&mut memo, &subset, root, &NeverQuery);
        assert_eq!(known, fresh, "{subset:?}");
        assert!(known.iter().all(|label| all.contains(label)), "{subset:?}");
    }
}

#[test]
fn a_wider_scope_queries_only_the_targets_the_run_has_not_seen() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &strings(&["//app:gen"]), root, &graph));
    drop(graph.take_runs());
    let wider = widen(
        &mut memo,
        &strings(&["//app:gen", "//app:nested"]),
        root,
        &graph,
    );
    assert_eq!(
        wider,
        strings(&[
            "//app:deep.txt",
            "//app:gen",
            "//app:gen.in",
            "//app:nested"
        ])
    );
    let runs = graph.take_runs();
    assert_eq!(
        runs.first().map(String::as_str),
        Some("set(\"//app:nested\")")
    );
    assert!(
        runs.iter().all(|run| !run.contains("//app:gen\"")),
        "{runs:?}"
    );
}

#[test]
fn a_pattern_scope_is_kept_as_a_group_and_teaches_its_targets() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let pattern = strings(&["//app/..."]);
    let mut memo = ScopedSources::default();
    let tree = widen(&mut memo, &pattern, root, &graph);
    assert!(tree.contains(&"//shared:a.json".to_owned()), "{tree:?}");
    assert_eq!(widen(&mut memo, &pattern, root, &NeverQuery), tree);
    assert_eq!(
        widen(&mut memo, &strings(&["//app:gen"]), root, &NeverQuery),
        strings(&["//app:gen", "//app:gen.in"])
    );
    assert!(!names_one_target("//app:all"));
    assert!(!names_one_target("//app/...:all"));
    assert!(names_one_target("//app:gen"));
}

#[test]
fn the_targets_that_loaded_are_kept_when_another_target_fails_to_load() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    drop(graph.nodes.borrow_mut().insert(
        "//broken:lib".to_owned(),
        Node::Rule("rust_library", strings(&["//broken:lib.rs"])),
    ));
    let _broken = graph.broken.borrow_mut().insert("//broken:lib".to_owned());
    let union = strings(&["//app:gen", "//broken:lib", "//other:lib"]);
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &union, root, &graph));
    drop(graph.take_runs());
    let loaded = strings(&["//app:gen", "//other:lib"]);
    let fresh = widened(&loaded, root, &graph);
    drop(graph.take_runs());
    assert_eq!(widen(&mut memo, &loaded, root, &NeverQuery), fresh);
    drop(widen(&mut memo, &union, root, &graph));
    assert_eq!(graph.take_runs(), strings(&["set(\"//broken:lib\")"]));
}

#[test]
fn nothing_is_kept_when_an_input_of_the_scope_fails_to_load() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let _broken = graph
        .broken
        .borrow_mut()
        .insert("//shared:files".to_owned());
    let scope = strings(&["//app:gen", "//app:lib"]);
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &scope, root, &graph));
    drop(graph.take_runs());
    drop(widen(&mut memo, &scope, root, &graph));
    assert_ne!(
        graph.take_runs(),
        Vec::<String>::new(),
        "the inputs of //app:lib were not all resolved"
    );
}
