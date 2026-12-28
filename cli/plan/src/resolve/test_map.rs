use super::{ResolveError, RuleGraph};

pub(crate) fn tests_for_owners(
    mut owners: Vec<String>,
    graph: &RuleGraph,
) -> Result<Vec<String>, ResolveError> {
    let tests = graph.tests_of(&graph.near_test_candidates(&owners));
    if tests.is_empty() {
        let written = owners.clone();
        owners.retain(|owner| {
            owner
                .strip_suffix("_upstream")
                .is_none_or(|wrapper| !written.iter().any(|other| other == wrapper))
        });
        owners.sort();
        return Err(ResolveError::NoTests { owners });
    }
    Ok(tests)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::{FakeQuery, QueryFailure, QueryResult};
    use dx_testing::cli::{graph_rule, graph_rule_of_kind as kind, strings};

    fn graph() -> String {
        crate::resolve::rule_graph::packages_expression(&strings(&["//pkg:a.py"]))
    }

    fn lib_graph() -> QueryResult {
        FakeQuery::graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
            kind(
                "//pkg:e2e",
                "sh_test",
                &["//pkg:lib", "@@android+sdk//:core"],
                &[],
            ),
            graph_rule("//pkg:bin", &["//pkg:lib"], &[]),
            graph_rule("//other:bin", &["//other:main.py"], &[]),
        ])
    }

    fn try_map(query: &FakeQuery, owners: &[&str]) -> Result<Vec<String>, ResolveError> {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-map-");
        let owners = strings(owners);
        let graph = RuleGraph::load_packages(scratch.path(), query, &[], &owners)?;
        tests_for_owners(owners, &graph)
    }

    fn map(query: &FakeQuery, owners: &[&str]) -> Vec<String> {
        try_map(query, owners).expect("map")
    }

    #[test]
    fn tests_come_from_the_graph_kinds_in_one_query() {
        let query = FakeQuery::new(vec![lib_graph()]);
        let got = map(&query, &["//pkg:lib"]);
        assert_eq!(got, strings(&["//pkg:e2e", "//pkg:unit"]));
        assert_eq!(query.expressions(), [graph()]);
    }

    #[test]
    fn custom_test_rule_names_count_by_kind_not_target_name() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//pkg:lib", &[], &[]),
            kind("//pkg:custom_check", "my_test", &["//pkg:lib"], &[]),
            graph_rule("//pkg:plain_test", &["//pkg:lib"], &[]),
        ])]);
        let got = map(&query, &["//pkg:lib"]);
        assert_eq!(got, strings(&["//pkg:custom_check"]));
    }

    fn suite_graph(suite_tags: &[&str]) -> QueryResult {
        FakeQuery::graph(&[
            graph_rule("//pkg:lib", &[], &[]),
            kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
            kind(
                "//pkg:flaky",
                "py_test",
                &["//pkg:lib"],
                &["manual", "flaky"],
            ),
            kind("//other:t", "py_test", &[], &[]),
            kind(
                "//pkg:suite",
                "test_suite",
                &["//pkg:unit", "//pkg:flaky", "//pkg:nested"],
                suite_tags,
            ),
            kind(
                "//pkg:nested",
                "test_suite",
                &["//other:t", "//pkg:suite"],
                &[],
            ),
        ])
    }

    #[test]
    fn suites_expand_to_their_tests_once_and_filter_by_tag() {
        let query = FakeQuery::new(vec![suite_graph(&[])]);
        let got = map(&query, &["//pkg:lib"]);
        assert_eq!(got, strings(&["//other:t", "//pkg:flaky", "//pkg:unit"]));

        let query_second = FakeQuery::new(vec![suite_graph(&["-flaky"])]);
        let got_second = map(&query_second, &["//pkg:lib"]);
        assert_eq!(got_second, strings(&["//other:t", "//pkg:unit"]));

        let query_third = FakeQuery::new(vec![suite_graph(&["medium", "manual"])]);
        let got_third = map(&query_third, &["//pkg:lib"]);
        assert_eq!(
            got_third,
            strings(&["//other:t", "//pkg:flaky", "//pkg:unit"])
        );

        let query_fourth = FakeQuery::new(vec![suite_graph(&["small"])]);
        let got_fourth = map(&query_fourth, &["//pkg:lib"]);
        assert_eq!(
            got_fourth,
            strings(&["//other:t", "//pkg:unit"]),
            "unit uses the owner and the untagged nested suite keeps other:t"
        );
    }

    #[test]
    fn empty_test_mapping_suggests_explicit_label() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule("//pkg:bin", &["//pkg:lib"], &[]),
        ])]);
        let err = try_map(&query, &["//pkg:lib"]).expect_err("empty mapping");
        assert_eq!(
            err,
            ResolveError::NoTests {
                owners: strings(&["//pkg:lib"]),
            }
        );
        assert!(
            err.to_string().contains("tests in other packages"),
            "actionable: {err}"
        );
    }

    #[test]
    fn graph_failures_keep_the_bazel_status_and_excerpt() {
        let query = FakeQuery::new(vec![FakeQuery::failed("\n  query failed: blah  \nmore\n")]);
        let err = try_map(&query, &["//pkg:lib"]).expect_err("failed");
        assert_eq!(
            err,
            ResolveError::QueryFailed {
                label: graph(),
                failure: QueryFailure::exit_for_test(2, "  query failed: blah\nmore"),
            }
        );
    }

    #[test]
    fn no_tests_error_renders_owners_and_guidance() {
        let error = ResolveError::NoTests {
            owners: strings(&["//a:lib", "//b:lib"]),
        };
        let text = error.to_string();
        assert!(text.contains("//a:lib //b:lib"), "{text}");
        assert!(text.contains("//tests/..."), "{text}");
    }

    #[test]
    fn a_wrapped_upstream_target_is_not_named_as_an_owner() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule("//pkg:lib_upstream", &["//pkg:a.py"], &[]),
            graph_rule("//pkg:raw_upstream", &["//pkg:a.py"], &[]),
        ])]);
        let err = try_map(
            &query,
            &["//pkg:lib_upstream", "//pkg:lib", "//pkg:raw_upstream"],
        )
        .expect_err("no tests");
        assert_eq!(
            err,
            ResolveError::NoTests {
                owners: strings(&["//pkg:lib", "//pkg:raw_upstream"]),
            }
        );
    }

    #[test]
    fn tests_one_hop_from_the_owner_run_and_deeper_ones_do_not() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule("//app:bin", &["//pkg:lib"], &[]),
            kind("//app:deep", "py_test", &["//app:bin"], &[]),
            kind("//app:direct", "py_test", &["//pkg:lib"], &[]),
            kind("//pkg:sibling", "py_test", &["//pkg:other.py"], &[]),
        ])]);
        let got = map(&query, &["//pkg:lib"]);
        assert_eq!(got, strings(&["//app:direct", "//pkg:sibling"]));
    }

    #[test]
    fn a_test_behind_a_manual_wrapper_is_not_reached() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule("//app:wrapper", &["//pkg:lib"], &["manual"]),
            kind("//app:t", "py_test", &["//app:wrapper"], &[]),
        ])]);
        let err = try_map(&query, &["//pkg:lib"]).expect_err("no near tests");
        assert_eq!(
            err,
            ResolveError::NoTests {
                owners: strings(&["//pkg:lib"]),
            }
        );
    }

    #[test]
    fn a_manual_test_that_depends_on_the_owner_is_left_out() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            kind("//pkg:browser", "py_test", &["//pkg:lib"], &["manual"]),
            kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
        ])]);
        let got = map(&query, &["//pkg:lib"]);
        assert_eq!(got, strings(&["//pkg:unit"]));
    }

    #[test]
    fn a_manual_test_that_owns_the_file_is_found() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[kind(
            "//pkg:manual_test",
            "py_test",
            &["//pkg:a.py"],
            &["manual"],
        )])]);
        let got = map(&query, &["//pkg:manual_test"]);
        assert_eq!(got, strings(&["//pkg:manual_test"]));
        assert_eq!(query.expressions(), [graph()]);
    }

    #[test]
    fn an_owner_missing_from_the_graph_reports_no_tests_after_the_graph_only() {
        let query = FakeQuery::new(vec![FakeQuery::graph(&[graph_rule(
            "//other:bin",
            &["//other:main.py"],
            &[],
        )])]);
        let err = try_map(&query, &["//pkg:gone"]).expect_err("no candidates");
        assert_eq!(
            err,
            ResolveError::NoTests {
                owners: strings(&["//pkg:gone"]),
            }
        );
        assert_eq!(query.expressions(), [graph()]);
    }
}
