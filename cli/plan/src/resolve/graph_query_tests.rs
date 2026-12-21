use super::*;
use crate::resolve::FakeQuery;
use crate::resolve::rule_graph::{QUERY_FLAGS, packages_expression};
use dx_testing::cli::{graph_rule, graph_stdout};

fn graph_argv(expression: &str) -> Vec<String> {
    let mut argv = vec!["bazel".to_owned(), "query".to_owned()];
    argv.extend(QUERY_FLAGS.map(str::to_owned));
    argv.push(expression.to_owned());
    argv
}

fn asked(fake: &FakeQuery) -> Vec<Vec<String>> {
    fake.calls().into_iter().map(|(call, _)| call).collect()
}

#[test]
fn every_graph_query_asks_bazel_and_may_fetch() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-graph-query-");
    let lines = [graph_rule("//pkg:lib", &["//pkg:a.py"], &[])];
    for expression in [
        "kind('rule', //...)".to_owned(),
        packages_expression(&["//pkg:a.py".to_owned()]),
    ] {
        let fake = FakeQuery::new(vec![FakeQuery::graph(&lines), FakeQuery::graph(&lines)]);
        let argv = graph_argv(&expression);
        let run = || {
            LazyGraphQuery::new(&fake)
                .run_query(&argv, scratch.path())
                .unwrap()
        };
        assert_eq!(run().stdout, graph_stdout(&lines).into_bytes());
        assert_eq!(run().stdout, graph_stdout(&lines).into_bytes());
        let fetching: Vec<String> = argv
            .iter()
            .filter(|arg| *arg != "--repository_disable_download")
            .cloned()
            .collect();
        assert_eq!(asked(&fake), [fetching.clone(), fetching], "{expression}");
    }
}

#[test]
fn a_query_outside_the_graph_runs_as_asked() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-graph-query-");
    let fake = FakeQuery::new(vec![FakeQuery::ok("")]);
    let argv = graph_argv("kind('rule', attr(name, x, //...))");
    drop(
        LazyGraphQuery::new(&fake)
            .run_query(&argv, scratch.path())
            .unwrap(),
    );
    assert_eq!(asked(&fake), [argv]);
}
