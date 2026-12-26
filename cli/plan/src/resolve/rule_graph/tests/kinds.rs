use crate::resolve::{FakeQuery, QueryResult, ResolveError, RuleGraph};
use dx_testing::cli::{graph_rule_of_kind, graph_stdout};
use std::path::Path;

const NO_PACKAGES: &str = "ERROR: Skipping '//...': no targets found beneath ''\n";
const ALL_BROKEN: &str = "ERROR: error loading package '': cannot load '//:no.bzl': no such file\nERROR: Skipping '//...': no targets found beneath ''\n";
const BROKEN: &str = "ERROR: error loading package 'broken': bad syntax\n";

#[test]
fn a_target_is_found_by_its_rule_class() {
    let rules = [
        graph_rule_of_kind("//b:made_by_a_macro", "deployment", &[], &[]),
        graph_rule_of_kind("//a:npm", "deployment", &[], &[]),
        graph_rule_of_kind("//a:deployment", "filegroup", &["//a:stray.bzl"], &[]),
    ];
    let coloured = FakeQuery::coloured(ALL_BROKEN);
    for (code, stderr, class, want) in [
        (0, "", "deployment", Ok(Some("//a:npm"))),
        (0, "", "julia_pkg_resolve", Ok(None)),
        (3, BROKEN, "deployment", Ok(Some("//a:npm"))),
        (3, BROKEN, "julia_pkg_resolve", Err(())),
        (3, ALL_BROKEN, "julia_pkg_resolve", Err(())),
        (3, coloured.as_str(), "julia_pkg_resolve", Err(())),
    ] {
        let query = FakeQuery::new(vec![QueryResult {
            code: Some(code),
            stdout: graph_stdout(&rules).into_bytes(),
            stderr: stderr.as_bytes().to_vec(),
        }]);
        let graph = RuleGraph::load_main(Path::new("/w"), &query, &[]).expect("graph");
        assert_eq!(
            graph.target_of_kind(class, &[]).map_err(|error| {
                assert!(
                    matches!(error, ResolveError::QueryFailed { .. }),
                    "{error:?}"
                );
            }),
            want,
            "{class}, exit {code}"
        );
    }
}

#[test]
fn a_workspace_without_packages_has_an_empty_graph() {
    let query = FakeQuery::new(vec![QueryResult {
        code: Some(3),
        ..FakeQuery::failed(NO_PACKAGES)
    }]);
    let graph = RuleGraph::load_main(Path::new("/w"), &query, &[]).expect("graph");
    assert_eq!(graph.target_of_kind("deployment", &[]), Ok(None));
}
