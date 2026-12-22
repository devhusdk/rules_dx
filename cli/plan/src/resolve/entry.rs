use std::path::Path;

use dx_process::Scope;

use super::{
    PackageCache, QueryFailure, QueryRunner, ResolveError, ResolvedScope, SelectionContext,
    classify_generate_scopes, classify_scopes, exclude, files_graph, owners_in_graph,
    query::remembered_query_file, tests_for_owners,
};

#[inline]
pub fn resolve(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(workspace)?;
    let resolved = expand(scopes, workspace, runner, startup_options)?;
    exclude::apply(resolved, &excludes, scopes)
}

#[inline]
pub fn resolve_for_generate(
    scopes: &[String],
    workspace: &Path,
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(workspace)?;
    let resolved = if scopes.is_empty() {
        whole_repo()
    } else if scopes.iter().all(|scope| scope.starts_with("//")) {
        labels(classify_generate_scopes(scopes, workspace)?)
    } else {
        owners(classify_generate_scopes(scopes, workspace)?)
    };
    exclude::apply(resolved, &excludes, scopes)
}

#[inline]
pub fn resolve_for_test_with_selection(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    selection: &SelectionContext,
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(workspace)?;
    let resolved = expand_for_test(scopes, workspace, runner, startup_options, selection)?;
    exclude::apply(resolved, &excludes, scopes)
}

#[inline]
pub fn exclude_test_support(
    mut resolved: ResolvedScope,
    workspace: &Path,
    runner: &dyn QueryRunner,
    selection: &SelectionContext,
) -> Result<ResolvedScope, ResolveError> {
    let Some(expression) = exclude::test_support_query(&resolved) else {
        return Ok(resolved);
    };
    let label = "testonly support targets";
    let support = remembered_query_file(&expression, label, workspace, runner, |file| {
        selection
            .selection_query_file_argv("query", &[], file)
            .map_err(|error| {
                ResolveError::query(
                    label,
                    QueryFailure::Prepare {
                        detail: error.to_string(),
                    },
                )
            })
    })?;
    resolved.excluded.extend(support);
    Ok(resolved)
}

fn whole_repo() -> ResolvedScope {
    ResolvedScope {
        scope: Scope::Repository,
        targets: vec!["//...".to_owned()],
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

fn owners(targets: Vec<String>) -> ResolvedScope {
    ResolvedScope {
        scope: Scope::ResolvedOwners(targets.clone()),
        targets,
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

fn labels(labels: Vec<String>) -> ResolvedScope {
    ResolvedScope {
        scope: Scope::Labels(labels.clone()),
        targets: labels,
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

fn expand(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    if scopes.is_empty() {
        return Ok(whole_repo());
    }
    let mut cache = PackageCache::default();
    let classified = classify_scopes(scopes, workspace, &mut cache)?;
    if classified.files.is_empty() && classified.patterns.is_empty() {
        return Ok(labels(classified.labels));
    }
    let mut targets = classified.labels;
    if !classified.files.is_empty() {
        let graph = files_graph(&classified.files, workspace, runner, startup_options)?;
        targets.extend(owners_in_graph(&classified.files, &graph)?);
    }
    targets.extend(classified.patterns);
    targets.sort();
    targets.dedup();
    Ok(owners(targets))
}

fn expand_for_test(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    selection: &SelectionContext,
) -> Result<ResolvedScope, ResolveError> {
    if scopes.is_empty() {
        return Ok(whole_repo());
    }
    let mut cache = PackageCache::default();
    let classified = classify_scopes(scopes, workspace, &mut cache)?;
    if classified.files.is_empty() {
        if classified.patterns.is_empty() {
            return Ok(labels(classified.labels));
        }
        let mut targets = classified.labels;
        targets.extend(classified.patterns);
        targets.sort();
        targets.dedup();
        return Ok(owners(targets));
    }
    let graph = files_graph(&classified.files, workspace, runner, startup_options)?;
    let file_owners = owners_in_graph(&classified.files, &graph)?;
    let tests = tests_for_owners(&file_owners, &graph, selection)?;
    let mut targets = classified.labels;
    targets.extend(classified.patterns);
    targets.extend(tests);
    targets.sort();
    targets.dedup();
    Ok(owners(targets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::rule_graph::packages_expression;
    use crate::resolve::{BazelPackages, FakeQuery, MemoQuery, NeverQuery, QueryResult};
    use core::cell::RefCell;
    use dx_source_stamp::QueryMemo;
    use dx_test_scratch::{write, write_settled};
    use dx_testing::cli::{graph_rule, graph_rule_of_kind, graph_stdout, strings};
    use std::fs;
    use std::io;

    struct Routed {
        expressions: RefCell<Vec<String>>,
    }

    impl QueryRunner for Routed {
        fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
            None
        }
        fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
            None
        }
        fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            self.run_query(argv, cwd)
        }
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            let expression = match argv
                .iter()
                .find_map(|arg| arg.strip_prefix("--query_file="))
            {
                Some(path) => fs::read_to_string(path)?,
                None => argv.last().cloned().unwrap_or_default(),
            };
            self.expressions.borrow_mut().push(expression.clone());
            let (code, stdout) =
                if expression.contains("rdeps(//...") || expression.contains("@@android") {
                    (7i32, String::new())
                } else if [
                    packages_expression(&strings(&["//pkg:a.py"])),
                    "kind('rule', //...)".to_owned(),
                ]
                .contains(&expression)
                {
                    (
                        0i32,
                        graph_stdout(&[
                            graph_rule("//pkg:lib", &["//pkg:a.py", "//pkg:b.py"], &[]),
                            graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
                            graph_rule_of_kind(
                                "//pkg:e2e",
                                "sh_test",
                                &["//pkg:lib", "@@android+sdk//:core"],
                                &[],
                            ),
                        ]),
                    )
                } else {
                    (2i32, String::new())
                };
            Ok(QueryResult {
                code: Some(code),
                stdout: stdout.into_bytes(),
                stderr: b"ERROR: no such package '@@android+sdk//'\n".to_vec(),
            })
        }
    }

    #[test]
    fn generate_scope_maps_new_files_and_dirs_without_a_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-generate-scope-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "svc/new.py", "x = 1\n").unwrap();
        write(&workspace, "top.py", "x = 1\n").unwrap();
        write(&workspace, "fresh/deep/a.txt", "x").unwrap();
        let got = resolve_for_generate(&strings(&["svc/new.py"]), &workspace).expect("file");
        assert_eq!(got.targets, strings(&["//svc:all"]));
        let got_second =
            resolve_for_generate(&strings(&["top.py"]), &workspace).expect("root file");
        assert_eq!(got_second.targets, strings(&["//:all"]));
        let got_third = resolve_for_generate(&strings(&["fresh", "//other/..."]), &workspace)
            .expect("dir and label");
        assert_eq!(got_third.targets, strings(&["//fresh/...", "//other/..."]));
        let err = resolve_for_generate(&strings(&["missing.py"]), &workspace).unwrap_err();
        assert!(
            matches!(err, ResolveError::PathNotFound { scope: ref _scope }),
            "{err:?}"
        );
    }

    #[test]
    fn scope_maps_files_to_tests_and_keeps_patterns() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
        ]))]);
        write(&workspace, "other/BUILD.bazel", "").unwrap();
        let got = resolve_for_test_with_selection(
            &strings(&["pkg/a.py", "//other/..."]),
            &workspace,
            &query,
            &[],
            &SelectionContext::unconfigured(&[]),
        )
        .expect("resolve");
        assert_eq!(
            got.targets,
            strings(&["//other/...", "//pkg:unit"]),
            "owners are replaced by mapped tests"
        );
        assert_eq!(
            query.calls().len(),
            1,
            "the graph query maps files to tests"
        );
    }

    #[test]
    fn scope_with_orphan_file_reports_no_owner() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-orphan-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/orphan.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok(&graph_stdout(&[graph_rule(
            "//pkg:lib",
            &["//pkg:a.py"],
            &[],
        )]))]);
        let err = resolve_for_test_with_selection(
            &strings(&["pkg/a.py", "pkg/orphan.py"]),
            &workspace,
            &query,
            &[],
            &SelectionContext::unconfigured(&[]),
        )
        .expect_err("partial ownership must fail");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/orphan.py"]),
                labels: strings(&["//pkg:orphan.py"]),
            }
        );
        assert_eq!(query.calls().len(), 1);
    }

    #[test]
    fn a_file_resolves_to_its_owners_in_a_package_with_a_target_named_all() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-target-named-all-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let rules = [
            graph_rule_of_kind("//pkg:all", "test_suite", &["//pkg:unit"], &[]),
            graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
            graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
        ];
        let scope = strings(&["pkg/a.py"]);
        let owners = resolve(&scope, &workspace, &BazelPackages::new(&rules), &[]).expect("owners");
        assert_eq!(owners.targets, strings(&["//pkg:lib"]));
        for selection in selections() {
            let tests = resolve_for_test_with_selection(
                &scope,
                &workspace,
                &BazelPackages::new(&rules),
                &[],
                &selection,
            )
            .expect("tests");
            assert_eq!(tests.targets, strings(&["//pkg:unit"]));
        }
    }

    fn selections() -> [SelectionContext; 2] {
        [
            SelectionContext::unconfigured(&[]),
            SelectionContext::for_tests_configured(&[], &[]),
        ]
    }

    #[test]
    fn file_scopes_never_query_rdeps_over_the_workspace() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-no-rdeps-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        for selection in selections() {
            let query = Routed {
                expressions: RefCell::new(Vec::new()),
            };
            drop(
                resolve_for_test_with_selection(
                    &strings(&["pkg/a.py"]),
                    &workspace,
                    &query,
                    &[],
                    &selection,
                )
                .expect("resolve"),
            );
            let expressions = query.expressions.borrow();
            assert_eq!(
                *expressions,
                [packages_expression(&strings(&["//pkg:a.py"]))]
            );
        }
    }

    #[test]
    fn an_unloadable_external_repo_does_not_fail_a_file_scope() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-external-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        for selection in selections() {
            let query = Routed {
                expressions: RefCell::new(Vec::new()),
            };
            let got = resolve_for_test_with_selection(
                &strings(&["pkg/a.py"]),
                &workspace,
                &query,
                &[],
                &selection,
            )
            .expect("resolve");
            assert_eq!(got.targets, strings(&["//pkg:e2e", "//pkg:unit"]));
            assert_eq!(got.scope, Scope::ResolvedOwners(got.targets.clone()));
        }
    }

    #[test]
    fn file_scopes_resolve_owners_without_loading_external_repos() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-file-scope-external-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/b.py", "x = 1\n").unwrap();
        let query = Routed {
            expressions: RefCell::new(Vec::new()),
        };
        let got =
            resolve(&strings(&["pkg/a.py", "pkg/b.py"]), &workspace, &query, &[]).expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:lib"]));
        assert_eq!(got.scope, Scope::ResolvedOwners(strings(&["//pkg:lib"])));
        assert_eq!(
            *query.expressions.borrow(),
            [packages_expression(&strings(&["//pkg:a.py"]))]
        );
    }

    #[test]
    fn scope_without_files_matches_plain_resolve() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-labels-");
        let workspace = scratch.path().to_path_buf();
        let query = NeverQuery;
        write(&workspace, "b/BUILD.bazel", "").unwrap();
        let got = resolve_for_test_with_selection(
            &strings(&["//a:one", "//b/..."]),
            &workspace,
            &query,
            &[],
            &SelectionContext::unconfigured(&[]),
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//a:one", "//b/..."]));
        assert_eq!(got.scope, Scope::Labels(strings(&["//a:one", "//b/..."])));
    }

    #[test]
    fn scope_dir_only_resolves_without_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-dir-");
        let workspace = scratch.path().to_path_buf();
        dx_test_scratch::write(&workspace, "app/BUILD.bazel", "").expect("build file");
        let query = NeverQuery;
        let got = resolve_for_test_with_selection(
            &strings(&["app"]),
            &workspace,
            &query,
            &[],
            &SelectionContext::unconfigured(&[]),
        )
        .expect("dir");
        assert_eq!(got.targets, strings(&["//app/..."]));
    }

    #[test]
    fn support_targets_join_the_negative_patterns() {
        let query = FakeQuery::new(vec![FakeQuery::ok(
            "//pkg:fixture_bin\n//pkg:support_lib\n",
        )]);
        let resolved = ResolvedScope {
            excluded: strings(&["//third_party/..."]),
            ..owners(strings(&["//...", "//pkg:named_lib"]))
        };
        let selection = SelectionContext::unconfigured_with_options(
            &strings(&["--override_repository=foo=/x", "--config=ci"]),
            &[],
        );
        let scratch = support_workspace();
        let got =
            exclude_test_support(resolved, scratch.path(), &query, &selection).expect("query");
        assert_eq!(
            got.excluded,
            strings(&[
                "//third_party/...",
                "//pkg:fixture_bin",
                "//pkg:support_lib"
            ])
        );
        assert_eq!(got.targets, strings(&["//...", "//pkg:named_lib"]));
        assert_eq!(
            exclude::bazel_labels(&got),
            strings(&[
                "//...",
                "//pkg:named_lib",
                "-//third_party/...",
                "-//pkg:fixture_bin",
                "-//pkg:support_lib",
            ])
        );
        let calls = query.calls();
        let argv = &calls[0].0;
        assert!(
            argv.contains(&"--override_repository=foo=/x".to_owned()),
            "{argv:?}"
        );
        assert!(argv.contains(&"--config=ci".to_owned()), "{argv:?}");
        assert!(
            query.expressions()[0].contains("except set(\"//pkg:named_lib\")"),
            "{argv:?}"
        );
    }

    #[test]
    fn named_labels_skip_the_test_support_query() {
        let resolved = labels(strings(&["//pkg:unit", "//pkg:fixture_bin"]));
        let got = exclude_test_support(
            resolved.clone(),
            Path::new("/w"),
            &NeverQuery,
            &SelectionContext::unconfigured(&[]),
        )
        .expect("no query");
        assert_eq!(got, resolved);
    }

    fn support_workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-support-");
        write_settled(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write_settled(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        scratch
    }

    fn support(
        workspace: &Path,
        query: &FakeQuery,
        scope: &[&str],
    ) -> Result<Vec<String>, ResolveError> {
        exclude_test_support(
            owners(strings(scope)),
            workspace,
            &MemoQuery::new(query, QueryMemo::new(workspace, Vec::new())),
            &SelectionContext::unconfigured(&[]),
        )
        .map(|resolved| resolved.excluded)
    }

    #[test]
    fn unchanged_inputs_reuse_the_support_targets() {
        let scratch = support_workspace();
        let query = FakeQuery::new(vec![FakeQuery::ok("//pkg:fixture_bin\n")]);
        let first = support(scratch.path(), &query, &["//pkg/..."]).expect("query");
        assert_eq!(first, strings(&["//pkg:fixture_bin"]));
        let again = support(scratch.path(), &query, &["//pkg/..."]).expect("recorded");
        assert_eq!(again, first);
        assert_eq!(query.calls().len(), 1);
    }

    #[test]
    fn an_empty_support_set_is_reused() {
        let scratch = support_workspace();
        let query = FakeQuery::new(vec![FakeQuery::ok("")]);
        assert_eq!(
            support(scratch.path(), &query, &["//pkg/..."]).expect("query"),
            Vec::<String>::new()
        );
        assert_eq!(
            support(scratch.path(), &query, &["//pkg/..."]).expect("recorded"),
            Vec::<String>::new()
        );
        assert_eq!(query.calls().len(), 1);
    }

    #[test]
    fn an_edit_or_another_scope_queries_bazel_again() {
        let scratch = support_workspace();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:fixture_bin\n"),
            FakeQuery::ok("//pkg:fixture_bin\n//pkg:support_lib\n"),
            FakeQuery::ok("//other:fixture_bin\n"),
        ]);
        assert_eq!(
            support(scratch.path(), &query, &["//pkg/..."]).expect("query"),
            strings(&["//pkg:fixture_bin"])
        );
        write_settled(
            scratch.path(),
            "pkg/BUILD.bazel",
            "sh_binary(name = \"support_lib\")\n",
        )
        .unwrap();
        assert_eq!(
            support(scratch.path(), &query, &["//pkg/..."]).expect("edited"),
            strings(&["//pkg:fixture_bin", "//pkg:support_lib"])
        );
        assert_eq!(
            support(scratch.path(), &query, &["//other/..."]).expect("scope"),
            strings(&["//other:fixture_bin"])
        );
        assert_eq!(query.calls().len(), 3);
    }

    #[test]
    fn a_failed_query_is_not_reused() {
        let scratch = support_workspace();
        let query = FakeQuery::new(vec![
            FakeQuery::failed("ERROR: no such package"),
            FakeQuery::ok("//pkg:fixture_bin\n"),
        ]);
        assert_eq!(
            support(scratch.path(), &query, &["//pkg/..."]),
            Err(ResolveError::QueryFailed {
                label: "testonly support targets".to_owned(),
                failure: QueryFailure::exit_for_test(2, "ERROR: no such package"),
            })
        );
        assert_eq!(
            support(scratch.path(), &query, &["//pkg/..."]).expect("retried"),
            strings(&["//pkg:fixture_bin"])
        );
        assert_eq!(query.calls().len(), 2);
    }
}
