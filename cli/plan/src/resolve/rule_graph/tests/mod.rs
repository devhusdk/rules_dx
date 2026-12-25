use crate::resolve::rule_graph::RuleGraph;
use crate::resolve::{QueryResult, QueryRunner};
use core::cell::RefCell;
use dx_testing::cli::{graph_rule as rule, graph_stdout, strings};
use std::path::Path;

mod kinds;
mod languages;
mod loading;
mod ownership;
mod prebuilt_hub;
mod reach;
mod scope;
mod suites;

pub(crate) struct Answer {
    pub(crate) argv: RefCell<Vec<Vec<String>>>,
    pub(crate) code: Option<i32>,
    pub(crate) stdout: Vec<u8>,
}

impl QueryRunner for Answer {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> std::io::Result<QueryResult> {
        self.argv.borrow_mut().push(argv.to_vec());
        Ok(QueryResult {
            code: self.code,
            stdout: self.stdout.clone(),
            stderr: b"ERROR: no such package\n".to_vec(),
        })
    }
}

fn graph(lines: &[String]) -> RuleGraph {
    let answer = Answer {
        code: Some(0i32),
        stdout: graph_stdout(lines).into_bytes(),
        argv: RefCell::new(Vec::new()),
    };
    RuleGraph::load_main(Path::new("/w"), &answer, &[]).expect("graph")
}

fn sample() -> RuleGraph {
    graph(&[
        rule("//a:lib", &["//a:a.txt", "//a:BUILD.bazel"], &[]),
        rule("//a:t", &["//a:lib"], &["premanual", "size"]),
        rule("//b:t", &["//a:lib", "@@ruby+x//:ruby"], &[]),
        rule("//c:m", &["//a:lib"], &["manual"]),
        rule("//c:t", &["//c:m"], &[]),
        rule("//d:lone", &["@@android+sdk//:core"], &[]),
    ])
}

fn reached(graph: &RuleGraph, labels: &[String]) -> Vec<String> {
    let mut rules: Vec<String> = graph
        .reach(labels)
        .into_iter()
        .filter(|label| graph.inputs.contains_key(*label))
        .map(str::to_owned)
        .collect();
    rules.sort();
    rules
}

fn reached_tests(graph: &RuleGraph, seeds: &[&str]) -> Vec<String> {
    graph.tests_of(&reached(graph, &strings(seeds)))
}
