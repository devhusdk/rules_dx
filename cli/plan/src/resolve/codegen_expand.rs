use std::path::Path;

use super::rule_graph::RuleGraph;
use super::{QueryRunner, ResolveError};

/// Expand codegen roots.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn expand_codegen_roots(
    label: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let graph = RuleGraph::load(workspace, runner, startup_options)?;
    let projections = graph.dependents_of_kind(label, dx_codegen::is_library_kind);
    Ok(dx_codegen::expand_roots(label, &projections))
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-").unwrap();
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
            calls[0].0.last().expect("expression"),
            "kind('rule', //...)"
        );
        assert_no_rdeps(&calls);
    }

    #[test]
    fn a_flatbuffers_library_graph_expands_to_the_library_plus_the_schema() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-fbs-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//schema:lib",
                "flatbuffers_library",
                &["//schema:a.fbs"],
                &[],
            ),
            graph_rule_of_kind(
                "//schema:lib_cc",
                "flatbuffers_cc_library",
                &["//schema:lib"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//schema:lib", &workspace, &query, &[]).expect("expand");
        assert_eq!(
            got,
            vec!["//schema:lib".to_owned(), "//schema:lib_cc".to_owned()]
        );
    }

    #[test]
    fn a_capnp_library_graph_expands_to_the_library_plus_the_schema() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-capnp-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//schema:lib",
                "capnproto_library",
                &["//schema:a.capnp"],
                &[],
            ),
            graph_rule_of_kind(
                "//schema:lib_cc",
                "capnproto_cc_library",
                &["//schema:lib"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//schema:lib", &workspace, &query, &[]).expect("expand");
        assert_eq!(
            got,
            vec!["//schema:lib".to_owned(), "//schema:lib_cc".to_owned()]
        );
    }

    #[test]
    fn a_capnp_rust_library_graph_expands_to_the_library_plus_the_schema() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-capnp-rs-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//schema:lib",
                "capnproto_library",
                &["//schema:a.capnp"],
                &[],
            ),
            graph_rule_of_kind(
                "//schema:lib_rs_generated",
                "_capnp_rust_srcs",
                &["//schema:lib"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//schema:lib", &workspace, &query, &[]).expect("expand");
        assert_eq!(
            got,
            vec![
                "//schema:lib".to_owned(),
                "//schema:lib_rs_generated".to_owned()
            ]
        );
    }

    #[test]
    fn a_capnp_java_library_graph_expands_to_the_library_plus_the_schema() {
        let scratch =
            dx_test_scratch::scratch("dx-resolve-test-codegen-expand-capnp-java-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//schema:lib",
                "capnproto_library",
                &["//schema:a.capnp"],
                &[],
            ),
            graph_rule_of_kind(
                "//schema:lib_java",
                "capnproto_java_library",
                &["//schema:lib"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//schema:lib", &workspace, &query, &[]).expect("expand");
        assert_eq!(
            got,
            vec!["//schema:lib".to_owned(), "//schema:lib_java".to_owned()]
        );
    }

    #[test]
    fn a_flatbuffers_rust_library_graph_expands_to_the_library_plus_the_schema() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-fbs-rs-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//schema:lib",
                "flatbuffers_library",
                &["//schema:a.fbs"],
                &[],
            ),
            graph_rule_of_kind(
                "//schema:lib_rs_generated",
                "_flatbuffers_rust_srcs",
                &["//schema:lib"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//schema:lib", &workspace, &query, &[]).expect("expand");
        assert_eq!(
            got,
            vec![
                "//schema:lib".to_owned(),
                "//schema:lib_rs_generated".to_owned()
            ]
        );
    }

    #[test]
    fn an_openapi_library_graph_expands_to_the_library_plus_the_spec() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-openapi-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule_of_kind(
                "//shop:spec",
                "api_spec_library",
                &["//shop:openapi.yaml"],
                &[],
            ),
            graph_rule_of_kind(
                "//shop:client",
                "api_spec_typescript_client",
                &["//shop:spec"],
                &[],
            ),
        ]))]);
        let got = expand_codegen_roots("//shop:spec", &workspace, &query, &[]).expect("expand");
        assert_eq!(
            got,
            vec!["//shop:client".to_owned(), "//shop:spec".to_owned()]
        );
    }

    #[test]
    fn a_graph_without_libraries_keeps_the_single_label() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-empty-").unwrap();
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
        let scratch = dx_test_scratch::scratch("dx-resolve-test-codegen-expand-fail-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![FakeQuery::failed("\n  query failed: blah  \nmore\n")]);
        let err = expand_codegen_roots("//core/codegen:result_proto", &workspace, &query, &[])
            .expect_err("failed");
        assert_eq!(
            err,
            ResolveError::QueryFailed {
                label: "kind('rule', //...)".to_owned(),
                failure: QueryFailure::exit_for_test(2, "  query failed: blah\nmore"),
            }
        );
    }
}
