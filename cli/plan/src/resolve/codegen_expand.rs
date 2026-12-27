use std::path::Path;

use super::rule_graph::RuleGraph;
use super::{QueryRunner, ResolveError};

#[inline]
pub fn expand_codegen_roots(
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let graph = RuleGraph::load_packages(workspace, runner, startup_options, &[label.to_owned()])?;
    let projections = graph.dependents_of_kind(label, dx_codegen::is_library_kind);
    Ok(dx_codegen::expand_roots(label, &projections))
}

#[inline]
pub fn repository_codegen_roots(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let graph = RuleGraph::load_main(workspace, runner, startup_options)?.require_complete()?;
    Ok(graph.wildcard_rules_of_kind(dx_codegen::is_library_kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::rule_graph::packages_expression;
    use crate::resolve::{FakeQuery, QueryFailure};
    use dx_testing::cli::{graph_rule_of_kind, graph_stdout};
    use std::path::PathBuf;

    fn assert_no_rdeps(calls: &[(Vec<String>, PathBuf)]) {
        for call in calls {
            let argv = &call.0;
            assert!(!argv.iter().any(|arg| arg.contains("rdeps(")), "{argv:?}");
        }
    }

    #[test]
    fn expansion_reads_the_rule_graph_and_unions_schema() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-codegen-expand-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//core/codegen:result_proto",
                "proto_library",
                &["//core/codegen:result.proto"],
                &[],
            ),
            graph_rule_of_kind(
                "//core/codegen:result_proto_rs",
                "rust_prost_library",
                &["//core/codegen:result_proto"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//core/codegen:result_proto", &workspace, &query, &[])
            .expect("expand");
        assert_eq!(
            got,
            vec![
                "//core/codegen:result_proto".to_owned(),
                "//core/codegen:result_proto_rs".to_owned(),
            ]
        );
        let calls = query.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, workspace, "expansion runs in the workspace");
        assert_eq!(
            calls[0].0.last(),
            Some(&packages_expression(&[
                "//core/codegen:result_proto".to_owned()
            ]))
        );
        assert_no_rdeps(&calls);
    }

    #[test]
    fn each_schema_library_expands_with_its_generated_libraries() {
        for (schema, schema_kind, source, generated, generated_kind) in [
            (
                "//schema:lib",
                "flatbuffers_library",
                "//schema:a.fbs",
                "//schema:lib_cc",
                "flatbuffers_cc_library",
            ),
            (
                "//schema:lib",
                "flatbuffers_library",
                "//schema:a.fbs",
                "//schema:lib_rs_generated",
                "_flatbuffers_rust_srcs",
            ),
            (
                "//schema:lib",
                "capnproto_library",
                "//schema:a.capnp",
                "//schema:lib_cc",
                "capnproto_cc_library",
            ),
            (
                "//schema:lib",
                "capnproto_library",
                "//schema:a.capnp",
                "//schema:lib_rs_generated",
                "_capnp_rust_srcs",
            ),
            (
                "//schema:lib",
                "capnproto_library",
                "//schema:a.capnp",
                "//schema:lib_java",
                "capnproto_java_library",
            ),
            (
                "//shop:spec",
                "api_spec_library",
                "//shop:openapi.yaml",
                "//shop:client",
                "api_spec_typescript_client",
            ),
        ] {
            let scratch = dx_test_scratch::tempdir("dx-resolve-test-codegen-expand-kinds-");
            let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
                graph_rule_of_kind(schema, schema_kind, &[source], &[]),
                graph_rule_of_kind(generated, generated_kind, &[schema], &[]),
            ]))]);
            let got = expand_codegen_roots(schema, scratch.path(), &query, &[]).expect("expand");
            let mut want = vec![schema.to_owned(), generated.to_owned()];
            want.sort();
            assert_eq!(got, want, "{generated_kind}");
        }
    }

    #[test]
    fn a_graph_without_libraries_keeps_the_single_label() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-codegen-expand-empty-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[graph_rule_of_kind(
            "//core/codegen:result_bin",
            "rust_binary",
            &["//core/codegen:result_proto"],
            &[],
        )]))]);
        let got = expand_codegen_roots("//core/codegen:result_proto", &workspace, &query, &[])
            .expect("expand");
        assert_eq!(got, vec!["//core/codegen:result_proto".to_owned()]);
        assert_no_rdeps(&query.calls());
    }

    #[test]
    fn expansion_failures_keep_the_bazel_status_and_excerpt() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-codegen-expand-fail-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::failed("\n  query failed: blah  \nmore\n")]);
        let err = expand_codegen_roots("//core/codegen:result_proto", &workspace, &query, &[])
            .expect_err("failed");
        assert_eq!(
            err,
            ResolveError::QueryFailed {
                label: packages_expression(&["//core/codegen:result_proto".to_owned()]),
                failure: QueryFailure::exit_for_test(2, "  query failed: blah\nmore"),
            }
        );
    }
}
