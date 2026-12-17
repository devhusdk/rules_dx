pub mod base;
pub mod changed;
pub mod classify;
pub mod client_env;
pub mod codegen_expand;
pub mod config_scope;
pub(crate) mod consumer_fixtures;
pub mod entry;
pub mod exclude;
pub(crate) mod extension_scope;
#[cfg(test)]
pub(crate) mod fake_query;
pub mod graph_cache;
pub mod graph_memo;
pub mod implicit_cache;
pub mod info_cache;
pub(crate) mod lock_inputs;
pub(crate) mod module_inputs;
pub mod module_scan;
pub mod packages;
pub mod query;
pub(crate) mod repo_watch;
pub mod repository_query;
pub mod rule_graph;
pub mod run_deploy;
pub(crate) mod rust_facts;
pub mod selection;
pub mod source_stamp;
pub mod test_map;
pub mod types;
pub mod wrapper_probe;

pub use changed::{
    AffectedSelection, AspectWidening, Baseline, BaselineStore, Comparison, LocalBaselineStore,
    ModuleInputCache, ModuleState, RcScope, RcState, RepoDigests, WidenedScope, baseline_id,
    baseline_key, carried_repos, changed_repos, compare, fetched_repos, git_exit_detail,
    head_state, merge_base, missing_base_shallow_error, repo_digests, resolve_affected,
    resolve_changed_repos, seed_repos, shallow_clone, unseen_env_repos,
};
pub(crate) use classify::{
    classify_generate_scopes, classify_scopes, owners_in_graph, parse_owners,
};
pub use classify::{first_line, path_filter, path_in_filter};
pub use codegen_expand::expand_codegen_roots;
pub use config_scope::{bound_config_files, with_source_labels};
pub use dx_tree_digest::digest_table::Table;
pub use entry::{
    exclude_test_support, resolve, resolve_for_generate, resolve_for_test_with_selection,
};
#[cfg(test)]
pub(crate) use fake_query::FakeQuery;
pub use graph_cache::{GraphCache, PersistentGraphQuery};
pub use graph_memo::MemoizedGraphQuery;
pub use info_cache::CachedInfo;
pub(crate) use packages::PackageCache;
pub use query::quote_set;
pub(crate) use query::run_label_query;
pub use query::run_label_query_file;
pub use repo_watch::{WatchMemo, WatchTable};
pub use repository_query::{RepositoryOptionsQuery, with_analysis_query};
pub use rule_graph::{Chain, GraphTiming, RuleDigests, RuleGraph, Scopes, package_group_digests};
pub use run_deploy::{
    DeployInfo, check_deployable, deploy_label_hint, resolve_deploy, resolve_run,
};
pub use selection::{SelectionContext, fetch_options, module_head, repository_options};
#[cfg(test)]
pub use test_map::map_owners_to_tests_with_selection;
pub use test_map::set_expression;
pub(crate) use test_map::tests_for_owners;
#[cfg(test)]
pub(crate) use types::NeverQuery;
pub use types::{
    GraphLoader, QueryFailure, QueryResult, QueryRunner, ResolveError, ResolvedScope, SeedRepos,
    ServedGraph,
};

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
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-control-names-");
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
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-query-io-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let resolve_err =
            resolve(&strings(&["pkg/a.py"]), &workspace, &FailIo, &[]).expect_err("io");
        assert!(
            matches!(resolve_err, ResolveError::QueryFailed { .. }),
            "{resolve_err:?}"
        );
        let run_err =
            resolve_run(&strings(&["pkg/a.py"]), &workspace, &FailIo, &[]).expect_err("io");
        assert!(
            matches!(run_err, ResolveError::QueryFailed { .. }),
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
            matches!(owners_err, ResolveError::QueryFailed { .. }),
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
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-not-a-dir-");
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
    fn scope_missing_files_fail() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-missing-");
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
    fn scope_rejects_external_and_relative() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-reject-");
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
