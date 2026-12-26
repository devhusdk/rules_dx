use std::path::Path;

use dx_adopt::SourceTree;
use dx_process::Scope;

use super::{
    PackageCache, QueryRunner, ResolveError, ResolvedScope, classify_generate_scopes,
    classify_scopes, exclude, files_graph, run_label_query_file, tests_for_owners,
    whole_files_graph,
};

#[derive(Clone, Copy)]
enum FileTargets {
    Checked,
    CompleteOwners,
    Owners,
    Tests,
}

#[inline]
pub fn resolve(
    scopes: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(tree)?;
    let resolved = expand(
        scopes,
        tree.root(),
        runner,
        startup_options,
        FileTargets::Owners,
    )?;
    exclude::apply(resolved, &excludes, scopes)
}

pub(super) fn resolve_named(
    scopes: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(tree)?;
    let resolved = expand(
        scopes,
        tree.root(),
        runner,
        startup_options,
        FileTargets::CompleteOwners,
    )?;
    let named = resolved.targets.clone();
    exclude::apply(resolved, &excludes, &named)
}

#[inline]
pub fn resolve_for_check(
    scopes: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(tree)?;
    let resolved = expand(
        scopes,
        tree.root(),
        runner,
        startup_options,
        FileTargets::Checked,
    )?;
    exclude::apply(resolved, &excludes, scopes)
}

#[inline]
pub fn resolve_for_generate(
    scopes: &[String],
    tree: &SourceTree,
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(tree)?;
    let resolved = if scopes.is_empty() {
        whole_repo()
    } else if scopes.iter().all(|scope| scope.starts_with("//")) {
        labels(classify_generate_scopes(scopes, tree.root())?)
    } else {
        owners(classify_generate_scopes(scopes, tree.root())?)
    };
    exclude::apply(resolved, &excludes, scopes)
}

#[inline]
pub fn resolve_for_test(
    scopes: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let excludes = exclude::load(tree)?;
    let resolved = expand(
        scopes,
        tree.root(),
        runner,
        startup_options,
        FileTargets::Tests,
    )?;
    exclude::apply(resolved, &excludes, scopes)
}

#[inline]
pub fn exclude_test_support(
    mut resolved: ResolvedScope,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let Some(expression) = exclude::test_support_query(&resolved) else {
        return Ok(resolved);
    };
    resolved.excluded.extend(run_label_query_file(
        &expression,
        "testonly support targets",
        workspace,
        runner,
        startup_options,
    )?);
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
    wanted: FileTargets,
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
        let load = if matches!(wanted, FileTargets::CompleteOwners) {
            whole_files_graph
        } else {
            files_graph
        };
        let (graph, file_owners) = load(&classified.files, workspace, runner, startup_options)?;
        targets.extend(match wanted {
            FileTargets::Checked => graph.without_forwarded(graph.with_source_users(file_owners)),
            FileTargets::CompleteOwners | FileTargets::Owners => {
                graph.without_forwarded(file_owners)
            }
            FileTargets::Tests => tests_for_owners(file_owners, &graph)?,
        });
    }
    targets.extend(classified.patterns);
    targets.sort();
    targets.dedup();
    Ok(owners(targets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::rule_graph::packages_expression;
    use crate::resolve::{BazelPackages, FakeQuery, NeverQuery, QueryFailure, QueryResult, tree};
    use core::cell::RefCell;
    use dx_test_scratch::write;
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
        let got = resolve_for_generate(&strings(&["svc/new.py"]), &tree(&workspace)).expect("file");
        assert_eq!(got.targets, strings(&["//svc:all"]));
        let got_second =
            resolve_for_generate(&strings(&["top.py"]), &tree(&workspace)).expect("root file");
        assert_eq!(got_second.targets, strings(&["//:all"]));
        let got_third =
            resolve_for_generate(&strings(&["fresh", "//other/..."]), &tree(&workspace))
                .expect("dir and label");
        assert_eq!(got_third.targets, strings(&["//fresh/...", "//other/..."]));
        let err = resolve_for_generate(&strings(&["missing.py"]), &tree(&workspace)).unwrap_err();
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
        let got = resolve_for_test(
            &strings(&["pkg/a.py", "//other/..."]),
            &tree(&workspace),
            &query,
            &[],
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
        let rules = || {
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//pkg:lib",
                &["//pkg:a.py"],
                &[],
            )]))
        };
        let query = FakeQuery::new(vec![rules(), rules()]);
        let err = resolve_for_test(
            &strings(&["pkg/a.py", "pkg/orphan.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect_err("partial ownership must fail");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/orphan.py"]),
                labels: strings(&["//pkg:orphan.py"]),
            }
        );
        assert_eq!(query.calls().len(), 2);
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
        let owners =
            resolve(&scope, &tree(&workspace), &BazelPackages::new(&rules), &[]).expect("owners");
        assert_eq!(owners.targets, strings(&["//pkg:lib"]));
        let tests = resolve_for_test(&scope, &tree(&workspace), &BazelPackages::new(&rules), &[])
            .expect("tests");
        assert_eq!(tests.targets, strings(&["//pkg:unit"]));
    }

    #[test]
    fn a_file_of_a_library_with_min_os_builds_its_stand_in_and_runs_every_test() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-library-min-os-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.swift", "let x = 1\n").unwrap();
        let forward = |name: &str, tags: &[&str]| {
            serde_json::json!({"type": "RULE", "rule": {
                "name": name,
                "ruleClass": "_swift_library_forward",
                "ruleInput": ["//pkg:a.swift", "//pkg:lib_upstream"],
                "attribute": [
                    {"name": "upstream", "stringValue": "//pkg:lib_upstream"},
                    {"name": "tags", "stringListValue": tags},
                ],
            }})
            .to_string()
        };
        let rules = [
            graph_rule("//pkg:lib_upstream", &["//pkg:a.swift"], &["manual"]),
            forward("//pkg:lib", &["manual"]),
            forward("//pkg:lib_min_os", &[]),
            graph_rule_of_kind("//pkg:unit", "swift_test", &["//pkg:lib"], &[]),
        ];
        let scope = strings(&["pkg/a.swift"]);
        let owners =
            resolve(&scope, &tree(&workspace), &BazelPackages::new(&rules), &[]).expect("owners");
        assert_eq!(owners.targets, strings(&["//pkg:lib_min_os"]));
        let tests = resolve_for_test(&scope, &tree(&workspace), &BazelPackages::new(&rules), &[])
            .expect("tests");
        assert_eq!(tests.targets, strings(&["//pkg:unit"]));
    }

    #[test]
    fn checking_and_testing_a_file_reach_the_test_that_compiles_its_library() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-source-users-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.rs", "\n").unwrap();
        let rules = [
            graph_rule("//pkg:lib", &["//pkg:a.rs"], &[]),
            serde_json::json!({"type": "RULE", "rule": {
                "name": "//pkg:lib_test",
                "ruleClass": "rust_test",
                "ruleInput": ["//pkg:lib"],
                "attribute": [{"name": "crate", "stringValue": "//pkg:lib"}],
            }})
            .to_string(),
        ];
        let scope = strings(&["pkg/a.rs"]);
        let query = BazelPackages::new(&rules);
        let checked = resolve_for_check(&scope, &tree(&workspace), &query, &[]).expect("check");
        assert_eq!(checked.targets, strings(&["//pkg:lib", "//pkg:lib_test"]));
        let tested = resolve_for_test(&scope, &tree(&workspace), &query, &[]).expect("test");
        assert_eq!(tested.targets, strings(&["//pkg:lib_test"]));
        let built = resolve(&scope, &tree(&workspace), &query, &[]).expect("build");
        assert_eq!(built.targets, strings(&["//pkg:lib"]));
    }

    #[test]
    fn file_scopes_never_query_rdeps_over_the_workspace() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-no-rdeps-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = Routed {
            expressions: RefCell::new(Vec::new()),
        };
        drop(
            resolve_for_test(&strings(&["pkg/a.py"]), &tree(&workspace), &query, &[])
                .expect("resolve"),
        );
        assert_eq!(
            *query.expressions.borrow(),
            [packages_expression(&strings(&["//pkg:a.py"]))]
        );
    }

    #[test]
    fn an_unloadable_external_repo_does_not_fail_a_file_scope() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-external-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = Routed {
            expressions: RefCell::new(Vec::new()),
        };
        let got = resolve_for_test(&strings(&["pkg/a.py"]), &tree(&workspace), &query, &[])
            .expect("resolve");
        assert_eq!(got.targets, strings(&["//pkg:e2e", "//pkg:unit"]));
        assert_eq!(got.scope, Scope::ResolvedOwners(got.targets.clone()));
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
        let got = resolve(
            &strings(&["pkg/a.py", "pkg/b.py"]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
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
        let got = resolve_for_test(
            &strings(&["//a:one", "//b/..."]),
            &tree(&workspace),
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got.targets, strings(&["//a:one", "//b/..."]));
        assert_eq!(got.scope, Scope::Labels(strings(&["//a:one", "//b/..."])));
    }

    #[test]
    fn scope_dir_only_resolves_without_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-test-test-scope-dir-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").expect("build file");
        let query = NeverQuery;
        let got =
            resolve_for_test(&strings(&["app"]), &tree(&workspace), &query, &[]).expect("dir");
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
        let got = exclude_test_support(resolved, Path::new("/w"), &query, &[]).expect("query");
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
        let expression = &query.expressions()[0];
        assert!(
            expression.contains("except set(\"//pkg:named_lib\")"),
            "{expression}"
        );
    }

    #[test]
    fn named_labels_skip_the_test_support_query() {
        let resolved = labels(strings(&["//pkg:unit", "//pkg:fixture_bin"]));
        let got = exclude_test_support(resolved.clone(), Path::new("/w"), &NeverQuery, &[])
            .expect("no query");
        assert_eq!(got, resolved);
    }

    #[test]
    fn every_run_asks_bazel_for_the_support_targets() {
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:fixture_bin\n"),
            FakeQuery::failed("ERROR: no such package"),
            FakeQuery::ok("//pkg:fixture_bin\n//pkg:support_lib\n"),
        ]);
        let support = || {
            exclude_test_support(
                owners(strings(&["//pkg/..."])),
                Path::new("/w"),
                &query,
                &[],
            )
            .map(|resolved| resolved.excluded)
        };
        assert_eq!(support(), Ok(strings(&["//pkg:fixture_bin"])));
        assert_eq!(
            support(),
            Err(ResolveError::QueryFailed {
                label: "testonly support targets".to_owned(),
                failure: QueryFailure::exit_for_test(2, "ERROR: no such package"),
            })
        );
        assert_eq!(
            support(),
            Ok(strings(&["//pkg:fixture_bin", "//pkg:support_lib"]))
        );
    }
}
