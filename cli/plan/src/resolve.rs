/// The base module.
pub mod base;
/// The changed module.
pub mod changed;
/// The classify module.
pub mod classify;
/// The codegen expand module.
pub mod codegen_expand;
/// The config scope module.
pub mod config_scope;
pub(in crate) mod consumer_fixtures;
/// The entry module.
pub mod entry;
/// The exclude module.
pub mod exclude;
pub(in crate) mod extension_scope;
#[cfg(test)]
pub(in crate) mod fake_query;
/// The graph cache module.
pub mod graph_cache;
/// The graph memo module.
pub mod graph_memo;
/// The info cache module.
pub mod info_cache;
pub(in crate) mod lock_inputs;
pub(in crate) mod module_diff;
pub(in crate) mod module_inputs;
/// The packages module.
pub mod packages;
/// The query module.
pub mod query;
pub(in crate) mod rc_diff;
/// The repository query module.
pub mod repository_query;
/// The rule graph module.
pub mod rule_graph;
/// The run deploy module.
pub mod run_deploy;
/// The selection module.
pub mod selection;
/// The test map module.
pub mod test_map;
/// The types module.
pub mod types;

pub use changed::{
    AffectedSelection, WidenedScope, collect_range, collect_working_tree, git_exit_detail,
    local_override_changes, merge_base, missing_base_shallow_error, resolve_affected,
    shallow_clone,
};
pub(in crate) use classify::{
    classify_generate_scopes, classify_scopes, owners_in_graph, parse_owners,
};
pub use classify::{first_line, path_filter, path_in_filter};
pub use codegen_expand::expand_codegen_roots;
pub use config_scope::{widen_config_scopes, with_source_labels};
pub use entry::{
    exclude_test_support, resolve, resolve_for_generate, resolve_for_test_with_selection,
};
#[cfg(test)]
pub(in crate) use fake_query::FakeQuery;
pub use graph_cache::{GraphCache, PersistentGraphQuery};
pub use graph_memo::MemoizedGraphQuery;
pub use info_cache::CachedInfo;
pub(in crate) use packages::PackageCache;
pub use query::quote_set;
pub(in crate) use query::run_label_query;
pub use query::run_label_query_file;
pub use repository_query::{RepositoryOptionsQuery, with_analysis_query, with_repository_options};
pub use rule_graph::RuleGraph;
pub use run_deploy::{
    DeployInfo, check_deployable, deploy_label_hint, resolve_deploy, resolve_run,
};
pub use selection::{SelectionContext, repository_options};
#[cfg(test)]
pub use test_map::map_owners_to_tests_with_selection;
pub use test_map::set_expression;
pub(in crate) use test_map::tests_for_owners;
#[cfg(test)]
pub(in crate) use types::NeverQuery;
pub use types::{QueryFailure, QueryResult, QueryRunner, ResolveError, ResolvedScope};

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;
    use dx_testing::cli::strings;
    use std::io;
    use std::path::Path;

    struct FailIo;

    impl QueryRunner for FailIo {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Err(io::Error::other("boom"))
        }
    }

    #[test]
    fn control_chars_in_names_are_rejected() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-control-names-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = NeverQuery;
        for scope in ["app\x01", "app\x01/main.py"] {
            assert_eq!(
                resolve_run(&strings(&[scope]), &workspace, &query, &[]).expect_err("control"),
                ResolveError::UnsupportedName {
                    scope: scope.to_owned(),
                },
                "{scope:?}"
            );
            assert_eq!(
                resolve(&strings(&[scope]), &workspace, &query, &[]).expect_err("control"),
                ResolveError::UnsupportedName {
                    scope: scope.to_owned(),
                },
                "{scope:?}"
            );
            assert_eq!(
                resolve_for_test_with_selection(
                    &strings(&[scope]),
                    &workspace,
                    &query,
                    &[],
                    &SelectionContext::unconfigured(&[])
                )
                .expect_err("control"),
                ResolveError::UnsupportedName {
                    scope: scope.to_owned(),
                },
                "{scope:?}"
            );
        }
    }

    #[test]
    fn query_io_errors_become_query_failed() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-query-io-").unwrap();
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let resolve_err =
            resolve(&strings(&["pkg/a.py"]), &workspace, &FailIo, &[]).expect_err("io");
        assert!(
            matches!(
                resolve_err,
                ResolveError::QueryFailed {
                    label: _label,
                    failure: _failure
                }
            ),
            "{resolve_err:?}"
        );
        let run_err =
            resolve_run(&strings(&["pkg/a.py"]), &workspace, &FailIo, &[]).expect_err("io");
        assert!(
            matches!(
                run_err,
                ResolveError::QueryFailed {
                    label: _label,
                    failure: _failure
                }
            ),
            "{run_err:?}"
        );
        let owners_err = map_owners_to_tests_with_selection(
            &strings(&["//pkg:lib"]),
            &workspace,
            &FailIo,
            &SelectionContext::unconfigured(&[]),
        )
        .expect_err("io");
        assert!(
            matches!(
                owners_err,
                ResolveError::QueryFailed {
                    label: _label,
                    failure: _failure
                }
            ),
            "{owners_err:?}"
        );
    }

    #[test]
    fn resolve_errors_render_actionable_messages() {
        let cases = [
            (ResolveError::EmptyScope, "empty scope"),
            (
                ResolveError::RelativeLabel {
                    scope: ":c".to_owned(),
                },
                ":c",
            ),
            (
                ResolveError::ExternalScope {
                    scope: "@r//p".to_owned(),
                },
                "@r//p",
            ),
            (
                ResolveError::OutsideWorkspace {
                    scope: "../x".to_owned(),
                },
                "../x",
            ),
            (
                ResolveError::PathNotFound {
                    scope: "n.py".to_owned(),
                },
                "n.py",
            ),
            (
                ResolveError::NotFileOrDir {
                    scope: "s".to_owned(),
                },
                "unsupported path",
            ),
            (
                ResolveError::NotAPackage {
                    scope: "docs/g.md".to_owned(),
                },
                "not a package",
            ),
            (
                ResolveError::UnsupportedName {
                    scope: "n".to_owned(),
                },
                "control characters",
            ),
            (
                ResolveError::NoOwner {
                    files: strings(&["f.py"]),
                    labels: strings(&["//:f.py"]),
                },
                "f.py",
            ),
            (
                ResolveError::QueryFailed {
                    label: "//:f.py".to_owned(),
                    failure: QueryFailure::Launch {
                        detail: "boom".to_owned(),
                    },
                },
                "boom",
            ),
        ];
        for (error, needle) in cases {
            assert!(error.to_string().contains(needle), "{error:?}");
        }
    }

    #[test]
    fn scope_through_a_regular_file_is_not_found() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-not-a-dir-").unwrap();
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg", "file, not dir\n").unwrap();
        let query = NeverQuery;
        for err in [
            resolve(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("resolve"),
            resolve_for_test_with_selection(
                &strings(&["pkg/a.py"]),
                &workspace,
                &query,
                &[],
                &SelectionContext::unconfigured(&[]),
            )
            .expect_err("resolve_for_test"),
            resolve_run(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("resolve_run"),
        ] {
            assert_eq!(
                err,
                ResolveError::PathNotFound {
                    scope: "pkg/a.py".to_owned(),
                },
                "{err:?}"
            );
        }
    }

    #[test]
    fn test_scope_missing_files_fail() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-test-scope-missing-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = NeverQuery;
        assert_eq!(
            resolve_for_test_with_selection(
                &strings(&["nope.py"]),
                &workspace,
                &query,
                &[],
                &SelectionContext::unconfigured(&[])
            )
            .expect_err("missing"),
            ResolveError::PathNotFound {
                scope: "nope.py".to_owned(),
            }
        );
        assert_eq!(
            resolve_run(&strings(&["nope.py"]), &workspace, &query, &[]).expect_err("missing"),
            ResolveError::PathNotFound {
                scope: "nope.py".to_owned(),
            }
        );
    }

    #[test]
    fn test_scope_rejects_external_and_relative() {
        let scratch = dx_test_scratch::scratch("dx-resolve-test-test-scope-reject-").unwrap();
        let workspace = scratch.path().to_path_buf();
        let query = NeverQuery;
        assert_eq!(
            resolve_for_test_with_selection(
                &strings(&["@r//p"]),
                &workspace,
                &query,
                &[],
                &SelectionContext::unconfigured(&[])
            )
            .expect_err("ext"),
            ResolveError::ExternalScope {
                scope: "@r//p".to_owned(),
            }
        );
        assert_eq!(
            resolve_for_test_with_selection(
                &strings(&[":c"]),
                &workspace,
                &query,
                &[],
                &SelectionContext::unconfigured(&[])
            )
            .expect_err("rel"),
            ResolveError::RelativeLabel {
                scope: ":c".to_owned(),
            }
        );
        assert_eq!(
            resolve_run(&strings(&["@r//p", "//a:b"]), &workspace, &query, &[]).expect("ext"),
            strings(&["@r//p", "//a:b"])
        );
        assert_eq!(
            resolve_run(&strings(&["@r"]), &workspace, &query, &[]).expect_err("bare repo"),
            ResolveError::ExternalScope {
                scope: "@r".to_owned(),
            }
        );
        assert_eq!(
            resolve_run(&strings(&[":c"]), &workspace, &query, &[]).expect_err("rel"),
            ResolveError::RelativeLabel {
                scope: ":c".to_owned(),
            }
        );
    }
}
