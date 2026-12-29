#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use crate::resolve::NeverQuery;
    use crate::resolve::rule_graph::packages_expression;
    use crate::resolve::with_analysis_query;
    use dx_test_scratch::write;
    use dx_testing::cli::{graph_rule, graph_stdout, strings};

    #[test]
    fn deploy_labels_mark_the_release_ones() {
        let all = strings(&["//deploy:production", "//deploy:staging"]);
        let release = strings(&["//deploy:production"]);
        assert_eq!(
            format_deploy_labels(&all, &release),
            "\ndeploy labels in this repo:\n  //deploy:production (release)\n  //deploy:staging"
        );
        assert_eq!(format_deploy_labels(&[], &release), "");
    }

    #[test]
    fn deploy_hint_runs_both_queries() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-deploy-hint-");
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//deploy:a\n//deploy:b\n"),
            FakeQuery::ok("//deploy:b\n"),
        ]);
        let hint = deploy_label_hint(scratch.path(), &query, &[]);
        assert!(hint.contains("//deploy:a\n"), "{hint}");
        assert!(hint.ends_with("//deploy:b (release)"), "{hint}");
        let calls = query.calls();
        assert_eq!(calls[0].0.last().expect("expr"), DEPLOYMENTS_QUERY);
        assert_eq!(
            calls[1].0.last().expect("expr"),
            &release_deployments_query("//...")
        );
    }

    #[test]
    fn run_labels_pass_through_without_query() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-labels-");
        let workspace = scratch.path().to_path_buf();
        let query = NeverQuery;
        let got = resolve_run(&strings(&["//app:bin"]), &workspace, &query, &[]).expect("resolve");
        assert_eq!(got, strings(&["//app:bin"]));
    }

    #[test]
    fn run_empty_scope_runs_the_only_executable() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-empty-one-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//app:bin\n//app:lib\n"),
            FakeQuery::ok("@@//app:bin|True\n@@//app:lib|False\n"),
        ]);
        let got = resolve_run(&[], &workspace, &query, &[]).expect("one");
        assert_eq!(got, strings(&["//app:bin"]));
        assert!(
            query.calls()[0]
                .0
                .last()
                .expect("expression")
                .contains("//...")
        );
    }

    #[test]
    fn wildcard_run_scopes_probe_no_manual_target_or_test_suite() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-manual-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").unwrap();
        for (scopes, universe) in [(&[][..], "//..."), (&["//app/..."], "//app/...")] {
            let query = FakeQuery::new(vec![
                FakeQuery::ok("//app:bin\n"),
                FakeQuery::ok("@@//app:bin|True\n"),
            ]);
            let got = resolve_run(&strings(scopes), &workspace, &query, &[]).expect("one");
            assert_eq!(got, strings(&["//app:bin"]), "{scopes:?}");
            let expression = query.calls()[0].0.last().cloned().expect("expression");
            let manual = exclude::with_tag("manual", &format!("kind('rule', {universe})"));
            let suites = format!("kind('^test_suite rule$', kind('rule', {universe}))");
            assert!(
                expression.ends_with(&format!(" except {manual} except {suites}")),
                "{expression}"
            );
        }
    }

    #[test]
    fn run_empty_scope_without_executables_is_no_runnable() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-empty-none-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//app:lib\n"),
            FakeQuery::ok("@@//app:lib|False\n"),
        ]);
        let err = resolve_run(&[], &workspace, &query, &[]).expect_err("none");
        assert!(
            matches!(err, ResolveError::NoRunnable { scopes: ref _scopes }),
            "{err}"
        );
    }

    #[test]
    fn run_empty_scope_lists_at_most_ten_executables() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-empty-many-");
        let workspace = scratch.path().to_path_buf();
        let labels: Vec<String> = (0i32..12i32).map(|i| format!("//app:b{i:02}")).collect();
        let listing = format!("{}\n", labels.join("\n"));
        let flags: String = labels
            .iter()
            .map(|label| format!("@@{label}|True\n"))
            .collect::<Vec<String>>()
            .concat();
        let query = FakeQuery::new(vec![FakeQuery::ok(&listing), FakeQuery::ok(&flags)]);
        let err = resolve_run(&[], &workspace, &query, &[]).expect_err("many");
        let text = err.to_string();
        assert!(
            text.starts_with("pass one of: //app:b00, //app:b01"),
            "{text}"
        );
        assert!(text.contains("//app:b09"), "{text}");
        assert!(!text.contains("//app:b10"), "{text}");
        assert!(text.ends_with("and 2 more"), "{text}");
    }

    #[test]
    fn run_file_resolves_single_binary_owner() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-file-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").unwrap();
        write(&workspace, "app/main.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//app:bin",
                &["//app:main.py"],
                &[],
            )])),
            FakeQuery::ok("@@//app:bin|True\n"),
        ]);
        let got =
            resolve_run(&strings(&["app/main.py"]), &workspace, &query, &[]).expect("resolve");
        assert_eq!(got, strings(&["//app:bin"]));
        let calls = query.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].0.last(),
            Some(&packages_expression(&strings(&["//app:main.py"])))
        );
        assert_eq!(calls[1].0[3], "cquery");
        assert!(calls[1].0.contains(&"--output=starlark".to_owned()));
    }

    #[test]
    fn run_file_passes_over_the_manual_target_a_wrapper_forwards() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-wrapped-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").unwrap();
        write(&workspace, "app/main.cpp", "int main() {}\n").unwrap();
        let wrapper = serde_json::json!({"type": "RULE", "rule": {
            "name": "//app:bin",
            "ruleInput": ["//app:bin_upstream", "//app:main.cpp"],
            "attribute": [{"name": "upstream", "stringValue": "//app:bin_upstream"}],
        }})
        .to_string();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[
                graph_rule("//app:bin_upstream", &["//app:main.cpp"], &["manual"]),
                wrapper,
            ])),
            FakeQuery::ok("@@//app:bin|True\n"),
        ]);
        let got =
            resolve_run(&strings(&["app/main.cpp"]), &workspace, &query, &[]).expect("resolve");
        assert_eq!(got, strings(&["//app:bin"]));
    }

    #[test]
    fn run_file_finds_the_escript_that_packs_its_application() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-escript-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "BUILD.bazel", "").unwrap();
        write(&workspace, "src/kv.erl", "-module(kv).\n").unwrap();
        let packs = |name: &str, kind: &str| {
            serde_json::json!({"type": "RULE", "rule": {
                "name": name,
                "ruleClass": kind,
                "ruleInput": ["//:kv_app"],
                "attribute": [{"name": "apps", "stringListValue": ["//:kv_app"]}],
            }})
            .to_string()
        };
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[
                graph_rule("//:kv_app", &["//:src/kv.erl"], &[]),
                packs("//:kv", "_escript_binary"),
                packs("//:kv_suite", "_ct_test"),
            ])),
            FakeQuery::ok("@@//:kv_app|False\n"),
            FakeQuery::ok("@@//:kv|True\n"),
        ]);
        let got = resolve_run(&strings(&["src/kv.erl"]), &workspace, &query, &[]).expect("resolve");
        assert_eq!(got, strings(&["//:kv"]));
        let asked = query.calls()[2].0.join(" ");
        assert!(!asked.contains("kv_suite"), "{asked}");
    }

    #[test]
    fn run_file_without_binary_reports_no_runnable() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-no-bin-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//pkg:lib",
                &["//pkg:a.py"],
                &[],
            )])),
            FakeQuery::ok("@@//pkg:lib|False\n"),
        ]);
        let err =
            resolve_run(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("no runnable");
        assert_eq!(
            err,
            ResolveError::NoRunnable {
                scopes: strings(&["pkg/a.py"]),
            }
        );
        assert!(err.to_string().contains("no executable target"), "{err}");
        assert!(err.to_string().contains("explicit runnable label"), "{err}");
    }

    #[test]
    fn run_file_without_any_owner_reports_no_owner() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-no-owner-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::ok("\n"), FakeQuery::ok("\n")]);
        let err =
            resolve_run(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("no owner");
        assert_eq!(
            err,
            ResolveError::NoOwner {
                files: strings(&["pkg/a.py"]),
                labels: strings(&["//pkg:a.py"]),
            }
        );
    }

    #[test]
    fn run_mixed_owned_and_orphan_files_report_orphan() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-partial-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/run.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/orphan.py", "x = 1\n").unwrap();
        let rules = || {
            FakeQuery::ok(&graph_stdout(&[
                graph_rule("//pkg:bin", &["//pkg:run.py"], &[]),
                graph_rule("//pkg:lib", &["//pkg:run.py"], &[]),
            ]))
        };
        let query = FakeQuery::new(vec![rules(), rules()]);
        let err = resolve_run(
            &strings(&["pkg/run.py", "pkg/orphan.py"]),
            &workspace,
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
    fn run_mixed_owned_files_select_runnable() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-multi-owned-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/run.py", "x = 1\n").unwrap();
        write(&workspace, "pkg/helper.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[
                graph_rule("//pkg:bin", &["//pkg:run.py"], &[]),
                graph_rule("//pkg:lib", &["//pkg:helper.py"], &[]),
            ])),
            FakeQuery::ok("@@//pkg:bin|True\n@@//pkg:lib|False\n"),
        ]);
        let got = resolve_run(
            &strings(&["pkg/run.py", "pkg/helper.py"]),
            &workspace,
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got, strings(&["//pkg:bin"]));
        assert_eq!(query.calls().len(), 2);
    }

    #[test]
    fn run_dir_with_two_binaries_reports_ambiguous_candidates() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-ambiguous-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//app:two\n//app:one\n"),
            FakeQuery::ok("@@//app:two|True\n@@//app:one|True\n"),
        ]);
        let err = resolve_run(&strings(&["app"]), &workspace, &query, &[]).expect_err("ambiguous");
        assert_eq!(
            err,
            ResolveError::AmbiguousRunnable {
                candidates: strings(&["//app:one", "//app:two"]),
            }
        );
        assert!(
            err.to_string().contains("multiple executable targets"),
            "{err}"
        );
        let calls = query.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].0.last().expect("expression"),
            concat!(
                "kind('rule', //app/...) except ",
                r#"attr(tags, "[\[ ]dx-check[,\]]", kind('rule', //app/...)) except "#,
                r#"attr(tags, "[\[ ]manual[,\]]", kind('rule', //app/...)) except "#,
                "kind('^test_suite rule$', kind('rule', //app/...))",
            )
        );
    }

    #[test]
    fn run_files_and_dirs_share_one_query_and_one_probe() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-shared-probe-");
        let workspace = scratch.path().to_path_buf();
        for package in ["app", "svc", "tools"] {
            write(&workspace, &format!("{package}/BUILD.bazel"), "").unwrap();
        }
        write(&workspace, "app/main.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//app:lib",
                &["//app:main.py"],
                &[],
            )])),
            FakeQuery::ok("//svc:lib\n//tools:bin\n"),
            FakeQuery::ok("@@//app:lib|False\n@@//svc:lib|False\n@@//tools:bin|True\n"),
        ]);
        let got = resolve_run(
            &strings(&["app/main.py", "svc", "tools"]),
            &workspace,
            &query,
            &[],
        )
        .expect("resolve");
        assert_eq!(got, strings(&["//tools:bin"]));
        assert_eq!(
            query.expressions(),
            [
                packages_expression(&strings(&["//app:main.py"])),
                concat!(
                    "kind('rule', //svc/... + //tools/...) except ",
                    r#"attr(tags, "[\[ ]dx-check[,\]]", kind('rule', //svc/... + //tools/...)) except "#,
                    r#"attr(tags, "[\[ ]manual[,\]]", kind('rule', //svc/... + //tools/...)) except "#,
                    "kind('^test_suite rule$', kind('rule', //svc/... + //tools/...))",
                )
                .to_owned(),
                "set(\"//app:lib\" \"//svc:lib\" \"//tools:bin\")".to_owned(),
            ]
        );
    }

    #[test]
    fn runnable_query_failures_are_query_failed() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-query-fail-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").unwrap();
        write(&workspace, "app/main.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![FakeQuery::failed("nope\n")]);
        let err =
            resolve_run(&strings(&["app/main.py"]), &workspace, &query, &[]).expect_err("fail");
        assert!(
            matches!(err, ResolveError::QueryFailed {
                label: ref _label,
                failure: ref _failure,
            }),
            "{err:?}"
        );
    }

    #[test]
    fn run_mixed_label_and_file_skips_label_in_second_pass() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-run-mixed-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "app/BUILD.bazel", "").unwrap();
        write(&workspace, "app/main.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//app:bin",
                &["//app:main.py"],
                &[],
            )])),
            FakeQuery::ok("@@//app:bin|True\n"),
        ]);
        let got = resolve_run(
            &strings(&["//app:bin", "app/main.py"]),
            &workspace,
            &query,
            &[],
        )
        .expect("mixed");
        assert_eq!(got, strings(&["//app:bin"]));
        assert_eq!(query.calls().len(), 2);
    }

    #[test]
    fn run_cross_pattern_order_is_input_order_with_sorted_batches() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-cross-pattern-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//b:two\n//b:one\n"),
            FakeQuery::ok("@@//b:two|True\n@@//b:one|True\n"),
            FakeQuery::ok("//a:two\n//a:one\n"),
            FakeQuery::ok("@@//a:two|True\n@@//a:one|True\n"),
        ]);
        write(&workspace, "a/BUILD.bazel", "").unwrap();
        write(&workspace, "b/BUILD.bazel", "").unwrap();
        let got = resolve_run(&strings(&["//b/...", "//a/..."]), &workspace, &query, &[])
            .expect("cross-pattern");
        assert_eq!(
            got,
            strings(&["//b:one", "//b:two", "//a:one", "//a:two"]),
            "batches stay in input order, each sorted"
        );
        let scratch_second = dx_test_scratch::tempdir("dx-resolve-run-test-dedup-");
        let workspace_second = scratch_second.path().to_path_buf();
        let query_second = FakeQuery::new(vec![
            FakeQuery::ok("//a:bin\n//a:other\n"),
            FakeQuery::ok("@@//a:bin|True\n@@//a:other|True\n"),
        ]);
        write(&workspace_second, "a/BUILD.bazel", "").unwrap();
        let got_second = resolve_run(
            &strings(&["//a:bin", "//a/..."]),
            &workspace_second,
            &query_second,
            &[],
        )
        .expect("dedup");
        assert_eq!(got_second, strings(&["//a:bin", "//a:other"]));
    }

    #[test]
    fn run_pattern_resolves_alias_to_actual_and_drops_nonexecutables() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-alias-actual-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:custom_run\n//pkg:run_alias\n//pkg:lib\n//pkg:suite\n"),
            FakeQuery::ok(
                "@@//pkg:custom_run|True\n@@//pkg:custom_run|True\n@@//pkg:lib|False\n@@//pkg:suite|False\n",
            ),
        ]);
        let got = resolve_run(&strings(&["pkg"]), &workspace, &query, &[]).expect("alias");
        assert_eq!(got, strings(&["//pkg:custom_run"]));
    }

    #[test]
    fn run_all_targets_of_a_package_expands_to_its_programs() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-all-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:bin\n//pkg:lib\n"),
            FakeQuery::ok("@@//pkg:bin|True\n@@//pkg:lib|False\n"),
        ]);
        let got = resolve_run(&strings(&["//pkg:all"]), &workspace, &query, &[]).expect("all");
        assert_eq!(got, strings(&["//pkg:bin"]));
    }

    #[test]
    fn executable_probe_failures_are_query_failed() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-probe-fail-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//pkg:bin",
                &["//pkg:a.py"],
                &[],
            )])),
            FakeQuery::failed("analysis failed\n"),
        ]);
        let err = resolve_run(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("probe");
        assert!(
            matches!(err, ResolveError::QueryFailed {
                label: ref _label,
                failure: ref _failure,
            }),
            "{err:?}"
        );
    }

    #[test]
    fn executable_probe_malformed_observation_is_query_failed() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-probe-malformed-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&graph_stdout(&[graph_rule(
                "//pkg:bin",
                &["//pkg:a.py"],
                &[],
            )])),
            FakeQuery::ok("//pkg:bin\n"),
        ]);
        let err =
            resolve_run(&strings(&["pkg/a.py"]), &workspace, &query, &[]).expect_err("malformed");
        assert!(
            matches!(err, ResolveError::QueryFailed {
                label: ref _label,
                failure: ref _failure,
            }),
            "{err:?}"
        );
    }

    #[test]
    fn executable_probe_reads_a_label_with_a_bar() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-run-test-probe-bar-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:a|b\n//pkg:lib\n"),
            FakeQuery::ok("@@//pkg:a|b|True\n@@//pkg:lib|False\n"),
        ]);
        let got = resolve_run(&strings(&["pkg"]), &workspace, &query, &[]).expect("bar");
        assert_eq!(got, strings(&["//pkg:a|b"]));
    }

    #[test]
    fn the_run_probe_analyses_with_the_options_of_the_run() {
        let options = strings(&["--copt=-g", "--run_env=A=1", "--config=ci"]);
        let query = FakeQuery::new(vec![
            FakeQuery::ok("//pkg:app\n"),
            FakeQuery::ok("@@//pkg:app|True\n"),
        ]);
        let workspace = Path::new("/work");
        with_analysis_query(&query, &options, BuildMode::Release, |runner| {
            let found = resolve_run(&[], workspace, runner, &[]).expect("run");
            assert_eq!(found, strings(&["//pkg:app"]));
        });
        let calls = query.calls();
        let (probe, _) = calls.last().expect("probe");
        let verb = probe
            .iter()
            .position(|arg| arg == "cquery")
            .expect("cquery");
        assert_eq!(
            probe[verb + 1..verb + 4],
            strings(&["--config=dx_build_release", "--copt=-g", "--config=ci"]),
            "{probe:?}"
        );
        assert!(
            !probe.iter().any(|arg| arg.starts_with("--run_env")),
            "{probe:?}"
        );
    }

    #[test]
    fn large_candidate_sets_go_through_a_query_file() {
        let candidates: Vec<String> = (0i32..4_000i32)
            .map(|index| format!("//services/pkg_{index}:binary_target"))
            .collect();
        let probe: String = candidates
            .iter()
            .map(|label| format!("{label}|True\n"))
            .collect::<Vec<String>>()
            .concat();
        let query = FakeQuery::new(vec![FakeQuery::ok(&probe)]);
        let got = filter_executables(&candidates, Path::new("/work"), &query, &[]).expect("probe");
        assert_eq!(got.len(), candidates.len());
        let calls = query.calls();
        let argv = &calls[0].0;
        assert!(argv.iter().any(|arg| arg.starts_with("--query_file=")));
        assert!(argv.iter().any(|arg| arg.starts_with("--starlark:expr=")));
        assert!(argv.iter().all(|arg| arg.len() < 4096));
    }

    #[test]
    fn release_deployments_name_each_load_error() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-deploy-load-errors-");
        let plain = "Loading: 1 package\nERROR: package contains errors: bad\nERROR: Evaluation of query failed\n";
        for stderr in [plain.to_owned(), FakeQuery::coloured(plain)] {
            let query = FakeQuery::new(vec![crate::resolve::QueryResult {
                code: Some(KEEP_GOING_PARTIAL),
                stdout: b"//deploy:a\n".to_vec(),
                stderr: stderr.into_bytes(),
            }]);
            let found = release_deployments("//...", scratch.path(), &query, &[]).expect("partial");
            assert_eq!(found.labels, strings(&["//deploy:a"]));
            assert_eq!(
                found.load_errors,
                strings(&[
                    "ERROR: package contains errors: bad",
                    "ERROR: Evaluation of query failed",
                ])
            );
        }
    }

    #[test]
    fn deploy_observation_carries_the_sbom_field() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-deploy-sbom-");
        let workspace = scratch.path().to_path_buf();
        let query = FakeQuery::new(vec![
            FakeQuery::ok("True|release|None|True|||out/app.spdx.json\n"),
            FakeQuery::ok("True|release|None|True|1MB|out/stamp\n"),
        ]);
        let with = check_deployable("//d:p", BuildMode::Release, &workspace, &query, &[])
            .expect("seven fields");
        assert_eq!(with.sbom, "out/app.spdx.json");
        let without = check_deployable("//d:p", BuildMode::Release, &workspace, &query, &[])
            .expect("six fields");
        assert_eq!(without.sbom, "");
        assert_eq!(without.size_stamp, "out/stamp");
    }
}
use dx_adopt::SourceTree;
use dx_tool_sys::text::plain_stderr;
use std::path::Path;

use super::classify::classify_run_scopes;
use super::fetch_options::without_run_options;
use super::packages::PackageCache;
use super::query::{query_file_option, quote_label, run_partial_query_file, write_query_file};
use super::rule_graph::is_pattern;
use super::types::KEEP_GOING_PARTIAL;
use super::{
    QueryFailure, QueryRunner, ResolveError, exclude, files_graph, parse_owners, quote_set,
    resolve, run_label_query,
};
use crate::args::BuildMode;
use crate::plan;
use core::str;
use std::collections::HashSet;

const CHOOSE_RUNNABLE_CAP: usize = 10;

pub const DEPLOYMENTS_QUERY: &str = r#"kind("^deployment rule$", //...)"#;

const RELEASE_DEPLOYMENTS: &str = "release deployments";

#[must_use]
#[inline]
pub fn release_deployments_query(universe: &str) -> String {
    exclude::with_tag(
        "release",
        &format!(r#"kind("^deployment rule$", {universe})"#),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeployTarget {
    Label(String),
    Release(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReleaseDeployments {
    pub labels: Vec<String>,
    pub load_errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeployInfo {
    pub app_raw: String,
    pub build_mode_raw: String,
    pub executable: bool,
    pub has_provider: bool,
    pub label: String,
    pub sbom: String,
    pub size_budget: String,
    pub size_stamp: String,
}

fn dir_runnable_expression(pattern: &str) -> String {
    let rules = format!("kind('rule', {pattern})");
    format!(
        "{} except {} except kind('^test_suite rule$', {rules})",
        exclude::without_checks(&rules),
        exclude::with_tag("manual", &rules)
    )
}

fn executable_probe_expr() -> String {
    "str(target.label) + '|' + str(target.files_to_run.executable != None)".to_owned()
}

fn starlark_cquery_argv(
    starlark: &str,
    label: &str,
    build_options: &[String],
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let required = [
        "--output=starlark".to_owned(),
        format!("--starlark:expr={starlark}"),
    ];
    plan::bazel_argv(
        "cquery",
        build_options,
        &required,
        &[],
        &[],
        startup_options,
    )
    .map_err(|error| {
        ResolveError::query(
            label,
            QueryFailure::Options {
                detail: error.to_string(),
            },
        )
    })
}

fn normalize_cquery_label(raw: &str) -> String {
    raw.strip_prefix("@@").unwrap_or(raw).to_owned()
}

fn filter_executables(
    candidates: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let expression = format!("set({})", quote_set(candidates));
    let file = write_query_file(&expression, &expression)?;
    let mut argv = starlark_cquery_argv(
        &executable_probe_expr(),
        &expression,
        &without_run_options(runner.build_options()),
        startup_options,
    )?;
    argv.push(query_file_option(&file));
    let result = ResolveError::run(runner, &argv, workspace, &expression)?;
    let malformed = |detail: &str| {
        ResolveError::query(
            &expression,
            QueryFailure::Output {
                detail: detail.to_owned(),
            },
        )
    };
    let text = str::from_utf8(&result.stdout)
        .ok()
        .ok_or_else(|| malformed("query output is not UTF-8"))?;
    let mut executables: Vec<String> = Vec::new();
    for line in text.lines() {
        let line_second = line.trim();
        if line_second.is_empty() {
            continue;
        }
        let (raw_label, flag) = line_second
            .rsplit_once('|')
            .ok_or_else(|| malformed("cquery returned a malformed executable observation"))?;
        match flag.trim() {
            "True" => executables.push(normalize_cquery_label(raw_label.trim())),
            "False" => {}
            _ => {
                return Err(malformed(
                    "cquery returned a malformed executable observation",
                ));
            }
        }
    }
    executables.sort();
    executables.dedup();
    Ok(executables)
}

fn is_run_pattern(label: &str) -> bool {
    is_pattern(label) || label.contains("...")
}

#[inline]
pub fn resolve_run(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    if scopes.is_empty() {
        return resolve_only_runnable(workspace, runner, startup_options);
    }
    let mut cache = PackageCache::default();
    let classified = classify_run_scopes(scopes, workspace, &mut cache)?;
    if classified.files.is_empty() && classified.patterns.is_empty() {
        if !classified.labels.iter().any(|label| is_run_pattern(label)) {
            return Ok(classified.labels);
        }
        let mut targets: Vec<String> = Vec::new();
        for label in &classified.labels {
            if is_run_pattern(label) {
                let all = run_label_query(
                    &dir_runnable_expression(label),
                    workspace,
                    runner,
                    startup_options,
                )?;
                targets.extend(filter_executables(
                    &all,
                    workspace,
                    runner,
                    startup_options,
                )?);
            } else {
                targets.push(label.clone());
            }
        }
        let mut seen = HashSet::new();
        targets.retain(|target| seen.insert(target.clone()));
        if targets.is_empty() {
            return Err(ResolveError::NoRunnable {
                scopes: scopes.to_vec(),
            });
        }
        return Ok(targets);
    }
    let mut rules: Vec<String> = Vec::new();
    let mut bundles: Vec<String> = Vec::new();
    if !classified.files.is_empty() {
        let (graph, owners) = files_graph(&classified.files, workspace, runner, startup_options)?;
        bundles = graph.bundling(&owners);
        rules.extend(graph.without_forwarded(owners));
    }
    if !classified.patterns.is_empty() {
        rules.extend(run_label_query(
            &dir_runnable_expression(&classified.patterns.join(" + ")),
            workspace,
            runner,
            startup_options,
        )?);
    }
    let mut candidates: Vec<String> = classified.labels;
    candidates.extend(filter_executables(
        &rules,
        workspace,
        runner,
        startup_options,
    )?);
    if candidates.is_empty() && !bundles.is_empty() {
        candidates = filter_executables(&bundles, workspace, runner, startup_options)?;
    }
    candidates.sort();
    candidates.dedup();
    if candidates.is_empty() {
        let mut paths = classified.paths;
        paths.sort();
        paths.dedup();
        return Err(ResolveError::NoRunnable { scopes: paths });
    }
    if candidates.len() > 1 {
        return Err(ResolveError::AmbiguousRunnable { candidates });
    }
    Ok(candidates)
}

fn resolve_only_runnable(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let all = run_label_query(
        &dir_runnable_expression("//..."),
        workspace,
        runner,
        startup_options,
    )?;
    let mut found = filter_executables(&all, workspace, runner, startup_options)?;
    match found.len() {
        0 => Err(ResolveError::NoRunnable {
            scopes: vec!["//...".to_owned()],
        }),
        1 => Ok(found),
        total => {
            found.truncate(CHOOSE_RUNNABLE_CAP);
            Err(ResolveError::ChooseRunnable {
                candidates: found,
                total,
            })
        }
    }
}

#[inline]
pub fn is_test(
    target: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<bool, ResolveError> {
    let expression = format!("tests({})", quote_label(target));
    let tests = run_label_query(&expression, workspace, runner, startup_options)?;
    Ok(!tests.is_empty())
}

#[inline]
pub fn deploy_label_hint(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> String {
    let Ok(all) = run_label_query(DEPLOYMENTS_QUERY, workspace, runner, startup_options) else {
        return String::new();
    };
    let release = run_label_query(
        &release_deployments_query("//..."),
        workspace,
        runner,
        startup_options,
    )
    .unwrap_or_default();
    format_deploy_labels(&all, &release)
}

#[must_use]
#[inline]
pub fn format_deploy_labels(all: &[String], release: &[String]) -> String {
    if all.is_empty() {
        return String::new();
    }
    let mut text = String::from("\ndeploy labels in this repo:");
    for label in all {
        text.push_str("\n  ");
        text.push_str(label);
        if release.contains(label) {
            text.push_str(" (release)");
        }
    }
    text
}

#[inline]
pub fn resolve_deploy(scopes: &[String], apply: bool) -> Result<DeployTarget, ResolveError> {
    let [ref scope] = *scopes else {
        return Err(ResolveError::DeployCount {
            count: scopes.len(),
        });
    };
    if !scope.starts_with("//") {
        return Err(ResolveError::DeployScope {
            scope: scope.clone(),
        });
    }
    if !is_pattern(scope) && !scope.contains("...") {
        return Ok(DeployTarget::Label(scope.clone()));
    }
    if apply {
        return Err(ResolveError::DeployScope {
            scope: scope.clone(),
        });
    }
    Ok(DeployTarget::Release(scope.clone()))
}

#[inline]
pub fn release_deployments(
    pattern: &str,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ReleaseDeployments, ResolveError> {
    let scope = resolve(
        &[pattern.to_owned()],
        &SourceTree::changing(workspace),
        runner,
        startup_options,
    )?;
    let expression = release_deployments_query(&exclude::query_set(&scope));
    let result = run_partial_query_file(
        &expression,
        &[],
        RELEASE_DEPLOYMENTS,
        workspace,
        runner,
        startup_options,
    )?;
    let labels = parse_owners(&result.stdout, RELEASE_DEPLOYMENTS)?;
    let mut load_errors = Vec::new();
    if result.code == Some(KEEP_GOING_PARTIAL) {
        load_errors.extend(
            plain_stderr(&result.stderr)
                .lines()
                .filter(|line| line.starts_with("ERROR: "))
                .map(str::to_owned),
        );
        if load_errors.is_empty() {
            load_errors.push(format!("Bazel exited {KEEP_GOING_PARTIAL}"));
        }
    }
    Ok(ReleaseDeployments {
        labels,
        load_errors,
    })
}

fn deploy_starlark_expr() -> String {
    const PROVIDER: &str = "//deploy/private:deployment.bzl%DeployInfo";
    let info = format!(
        "(providers(target).get('{PROVIDER}', None) or \
         providers(target).get('@@rules_dx+{PROVIDER}', None))"
    );
    format!(
        "'incompatible' if 'IncompatiblePlatformProvider' in (providers(target) or {{}}) else \
         str({info} != None) + '|' + \
         (str({info}.build_mode) if {info} != None else 'NONE') + '|' + \
         (str({info}.app) if {info} != None else 'NONE') + '|' + \
         str(target.files_to_run.executable != None) + '|' + \
         ({info}.size_budget if {info} != None else '') + '|' + \
         ({info}.size_stamp if {info} != None else '') + '|' + \
         ({info}.sbom if {info} != None else '')"
    )
}

fn deploy_query_argv(
    label: &str,
    build_mode: BuildMode,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    let mut argv = starlark_cquery_argv(
        &deploy_starlark_expr(),
        label,
        &[build_mode.config_flag()],
        startup_options,
    )?;
    argv.extend(["--".to_owned(), label.to_owned()]);
    Ok(argv)
}

#[inline]
pub fn check_deployable(
    label: &str,
    build_mode: BuildMode,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<DeployInfo, ResolveError> {
    let argv = deploy_query_argv(label, build_mode, startup_options)?;
    let result = ResolveError::run(runner, &argv, workspace, label)?;
    let malformed = |detail: &str| {
        ResolveError::query(
            label,
            QueryFailure::Output {
                detail: detail.to_owned(),
            },
        )
    };
    let text = str::from_utf8(&result.stdout)
        .ok()
        .ok_or_else(|| malformed("query output is not UTF-8"))?;
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| malformed("cquery returned no deploy observation"))?;
    if line == "incompatible" {
        return Err(ResolveError::Incompatible {
            label: label.to_owned(),
        });
    }
    let mut parts = line.split('|');
    let (Some(has), Some(build_mode_raw), Some(app_raw), Some(exe)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(malformed("cquery returned a malformed deploy observation"));
    };
    let size_budget = parts.next().unwrap_or("").to_owned();
    let size_stamp = parts.next().unwrap_or("").to_owned();
    let sbom = parts.next().unwrap_or("").to_owned();
    if parts.next().is_some() {
        return Err(malformed("cquery returned a malformed deploy observation"));
    }
    let has_provider = match has {
        "True" => true,
        "False" => false,
        _ => {
            return Err(malformed("cquery returned a malformed deploy observation"));
        }
    };
    let executable = match exe {
        "True" => true,
        "False" => false,
        _ => {
            return Err(malformed("cquery returned a malformed deploy observation"));
        }
    };
    if !has_provider && !executable {
        return Err(ResolveError::NotDeployable {
            label: label.to_owned(),
        });
    }
    Ok(DeployInfo {
        label: label.to_owned(),
        has_provider,
        build_mode_raw: build_mode_raw.to_owned(),
        app_raw: app_raw.to_owned(),
        executable,
        size_budget,
        size_stamp,
        sbom,
    })
}
