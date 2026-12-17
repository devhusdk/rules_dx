use super::*;
use crate::resolve::query::run_partial_label_query_file;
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
    edit: RefCell<Option<(PathBuf, String)>>,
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
            edit: RefCell::new(None),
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
        if let Some((path, text)) = self.edit.borrow_mut().take() {
            fs::write(path, text)?;
        }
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
    let scratch = dx_test_scratch::tempdir("dx-config-scope-table-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, ".bazelrc", "build --jobs=4\n").unwrap();
    write(root, "app/BUILD.bazel", "").unwrap();
    write(root, "app/defs.bzl", "").unwrap();
    write(root, "app/lib.rs", "").unwrap();
    scratch
}

fn forget_in_process(root: &Path) {
    drop(
        TABLES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(root),
    );
}

fn widened(scopes: &[String], root: &Path, runner: &dyn QueryRunner) -> Vec<String> {
    with_source_labels(scopes, root, runner, &[]).expect("scoped sources")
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
fn every_subset_of_a_queried_scope_answers_from_the_table_as_a_fresh_query_would() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let universe = strings(&UNIVERSE);
    let all = widened(&universe, root, &graph);
    assert_ne!(graph.take_runs(), Vec::<String>::new());
    forget_in_process(root);
    for mask in 1..(1u32 << universe.len()) {
        let subset: Vec<String> = universe
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1u32 << bit) != 0)
            .map(|(_, label)| label.clone())
            .collect();
        let fresh = scoped_sources(&subset, root, &graph, &[]).expect("fresh");
        assert!(fresh.loaded && fresh.resolved);
        let mut expected: BTreeSet<String> = subset.iter().cloned().collect();
        expected.extend(fresh.sources());
        drop(graph.take_runs());
        let cached = widened(&subset, root, &NeverQuery);
        assert_eq!(
            cached,
            expected.into_iter().collect::<Vec<_>>(),
            "{subset:?}"
        );
        assert!(cached.iter().all(|label| all.contains(label)), "{subset:?}");
    }
}

#[test]
fn a_wider_scope_queries_only_the_targets_the_table_lacks() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    drop(widened(&strings(&["//app:gen"]), root, &graph));
    drop(graph.take_runs());
    let wider = widened(&strings(&["//app:gen", "//app:nested"]), root, &graph);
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
    let tree = widened(&pattern, root, &graph);
    assert!(tree.contains(&"//shared:a.json".to_owned()), "{tree:?}");
    assert_ne!(graph.take_runs(), Vec::<String>::new());
    assert_eq!(widened(&pattern, root, &NeverQuery), tree);
    assert_eq!(
        widened(&strings(&["//app:gen"]), root, &NeverQuery),
        strings(&["//app:gen", "//app:gen.in"])
    );
    assert!(!names_one_target("//app:all"));
    assert!(!names_one_target("//app/...:all"));
    assert!(names_one_target("//app:gen"));
}

#[test]
fn the_table_outlives_the_process_and_every_key_input_recomputes_it() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let scope = strings(&["//app:gen"]);
    assert_eq!(
        widened(&scope, root, &graph),
        strings(&["//app:gen", "//app:gen.in"])
    );
    forget_in_process(root);
    assert_eq!(
        widened(&scope, root, &NeverQuery),
        strings(&["//app:gen", "//app:gen.in"]),
        "a later dx invocation reads the persisted table"
    );
    let edits = [
        ("app/BUILD.bazel", "genrule(name = \"gen\")\n"),
        ("app/defs.bzl", "X = 1\n"),
        (".bazelrc", "build --jobs=8\n"),
        ("MODULE.bazel", "module(name = \"demo\", version = \"1\")\n"),
        ("app/extra.in", ""),
    ];
    for (round, (rel, text)) in edits.into_iter().enumerate() {
        let input = format!("//app:in{round}.txt");
        if let Some(Node::Rule(_, inputs)) = graph.nodes.borrow_mut().get_mut("//app:gen") {
            inputs.push(input.clone());
        }
        drop(graph.nodes.borrow_mut().insert(input.clone(), Node::Source));
        drop(graph.take_runs());
        write(root, rel, text).unwrap();
        let after = widened(&scope, root, &graph);
        assert!(after.contains(&input), "{rel}: {after:?}");
        assert_ne!(graph.take_runs(), Vec::<String>::new(), "{rel} recomputes");
        assert_eq!(widened(&scope, root, &NeverQuery), after, "{rel} settles");
    }
    let startup = strings(&["--output_user_root=/elsewhere"]);
    drop(graph.take_runs());
    drop(with_source_labels(&scope, root, &graph, &startup).expect("other startup"));
    assert_ne!(
        graph.take_runs(),
        Vec::<String>::new(),
        "startup options recompute"
    );
}

#[test]
fn a_workspace_edit_during_the_query_is_not_recorded() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    *graph.edit.borrow_mut() = Some((root.join("app/BUILD.bazel"), "# edited\n".to_owned()));
    let scope = strings(&["//app:gen"]);
    drop(widened(&scope, root, &graph));
    drop(graph.take_runs());
    drop(widened(&scope, root, &graph));
    assert_ne!(
        graph.take_runs(),
        Vec::<String>::new(),
        "the answer raced an edit"
    );
    assert_eq!(
        widened(&scope, root, &NeverQuery),
        strings(&["//app:gen", "//app:gen.in"])
    );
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
    drop(widened(&union, root, &graph));
    drop(graph.take_runs());
    let loaded = strings(&["//app:gen", "//other:lib"]);
    let fresh = scoped_sources(&loaded, root, &graph, &[]).expect("fresh");
    drop(graph.take_runs());
    let mut expected: BTreeSet<String> = loaded.iter().cloned().collect();
    expected.extend(fresh.sources());
    assert_eq!(
        widened(&loaded, root, &NeverQuery),
        expected.into_iter().collect::<Vec<_>>()
    );
    drop(widened(&union, root, &graph));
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
    drop(widened(&scope, root, &graph));
    drop(graph.take_runs());
    drop(widened(&scope, root, &graph));
    assert_ne!(
        graph.take_runs(),
        Vec::<String>::new(),
        "the inputs of //app:lib were not all resolved"
    );
}

#[test]
fn the_table_survives_a_run_that_also_writes_owner_caches() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let scope = strings(&["//app:gen"]);
    let before = widened(&scope, root, &graph);
    for source in [
        "//app:lib.rs",
        "//app:bin.rs",
        "//app:deep.txt",
        "//app:gen.in",
        "//shared:a.json",
        "//shared:b.json",
        "//other:a.py",
    ] {
        let owners = run_partial_label_query_file(
            &format!("kind('source file', set(\"{source}\"))"),
            SOURCES_LABEL,
            root,
            &graph,
            &[],
        )
        .expect("owners");
        assert_eq!(owners, strings(&[source]));
    }
    forget_in_process(root);
    assert_eq!(widened(&scope, root, &NeverQuery), before);
}
