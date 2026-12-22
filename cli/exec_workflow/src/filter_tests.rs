use crate::test_support::Harness;
use core::fmt::Write as _;
use dx_cli_testing::invocation;

fn queried_rules(rules: &[(&str, &str, Option<&str>, Option<bool>)]) -> String {
    rules
        .iter()
        .fold(String::new(), |mut out, &(name, class, upstream, harness)| {
            let mut attributes = Vec::new();
            if let Some(upstream_name) = upstream {
                attributes.push(serde_json::json!({"name": "upstream", "stringValue": upstream_name}));
            }
            if let Some(libtest) = harness {
                attributes
                    .push(serde_json::json!({"name": "use_libtest_harness", "booleanValue": libtest}));
            }
            let target = serde_json::json!({"type": "RULE", "rule": {"name": name, "ruleClass": class, "attribute": attributes}});
            writeln!(out, "{target}").unwrap_or_default();
            out
        })
}

#[test]
fn and_coverage_forward_test_binary_args_to_bazel() {
    for command in ["test", "coverage"] {
        let harness = Harness::new("wf-test-args");
        harness
            .query
            .script_stdout(&queried_rules(&[("//pkg:unit", "py_test", None, None)]));
        let inv = invocation(&[command, "--", "--test_arg=--exact", "--test_filter=unit"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.argv.len(), 1, "{command}: {run:?}");
        let argv = &run.argv[0];
        let position = argv
            .iter()
            .position(|arg| arg == "--test_arg=--exact")
            .expect("test_arg reaches bazel");
        assert_eq!(
            &argv[position..position + 2],
            &[
                "--test_arg=--exact".to_owned(),
                "--test_filter=unit".to_owned()
            ],
            "{command}: {argv:?}"
        );
    }
}

#[test]
fn args_with_spaces_and_unicode_reach_bazel_as_single_arguments() {
    let unicode = "--test_arg=--name=h\u{e9}llo w\u{f6}rld \u{65e5}\u{672c}";
    for command in ["test", "coverage"] {
        let harness = Harness::new("wf-test-args-verbatim");
        harness
            .query
            .script_stdout(&queried_rules(&[("//pkg:unit", "py_test", None, None)]));
        let inv = invocation(&[
            command,
            "--",
            unicode,
            "--test_arg=--sentinel",
            "--test_arg=--ignored",
        ]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.argv.len(), 1, "{command}: {run:?}");
        let argv = &run.argv[0];
        let position = argv
            .iter()
            .position(|arg| arg == unicode)
            .expect("the unicode test_arg reaches bazel");
        assert_eq!(
            &argv[position..position + 3],
            &[
                unicode.to_owned(),
                "--test_arg=--sentinel".to_owned(),
                "--test_arg=--ignored".to_owned()
            ],
            "{command}: {argv:?}"
        );
        assert_eq!(
            argv.iter()
                .filter(|arg| arg.starts_with("--test_arg"))
                .count(),
            3,
            "{command}: {argv:?}"
        );
    }
}

#[test]
fn filter_reaches_rust_test_binaries_as_a_libtest_filter() {
    for command in ["test", "coverage"] {
        let harness = Harness::new("wf-rust-filter");
        harness.query.script_stdout(&queried_rules(&[
            (
                "//cli:dx_cli_test",
                "_rust_forward_test",
                Some("//cli:dx_cli_test_upstream"),
                None,
            ),
            ("//cli:dx_cli_test_upstream", "rust_test", None, Some(true)),
            ("//cli:raw_test", "rust_test", None, None),
        ]));
        let inv = invocation(&[command, "--", "--test_filter=slots"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        let queries = harness.query.calls.borrow();
        assert_eq!(queries.len(), 1, "{command}: {queries:?}");
        assert!(harness.query.info_calls.borrow().is_empty(), "{command}");
        let query = &queries[0];
        assert!(query.contains(&"query".to_owned()), "{query:?}");
        assert!(
            query.contains(&"--output=streamed_jsonproto".to_owned()),
            "{query:?}"
        );
        assert_eq!(
            query.last().map(String::as_str),
            Some(
                "let tests = tests(\"//...\") + labels(upstream, tests(\"//...\")) in $tests + labels(upstream, $tests)"
            ),
            "{query:?}"
        );
        let argv = &run.argv[0];
        let filter = argv
            .iter()
            .position(|arg| arg == "--test_filter=slots")
            .expect("test_filter reaches bazel");
        let test_arg = argv
            .iter()
            .position(|arg| arg == "--test_arg=slots")
            .expect("filter reaches the rust test binary");
        assert!(filter < test_arg, "{command}: {argv:?}");
    }
}

#[test]
fn filter_skips_the_libtest_filter_for_tests_without_the_harness() {
    for command in ["test", "coverage"] {
        let harness = Harness::new("wf-rust-no-harness");
        harness.query.script_stdout(&queried_rules(&[
            (
                "//cli:raw_test",
                "_rust_forward_test",
                Some("//cli:raw_test_upstream"),
                None,
            ),
            ("//cli:raw_test_upstream", "rust_test", None, Some(false)),
        ]));
        let inv = invocation(&[command, "--", "--test_filter=slots"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(harness.query.calls.borrow().len(), 1, "{command}");
        let argv = &run.argv[0];
        assert!(
            !argv.iter().any(|arg| arg.starts_with("--test_arg")),
            "{command}: {argv:?}"
        );
        assert!(argv.contains(&"--test_filter=slots".to_owned()), "{argv:?}");
    }
}

#[test]
fn filter_kind_query_failure_stops_before_bazel() {
    for command in ["test", "coverage"] {
        let harness = Harness::new("wf-rust-filter-fails");
        harness.query.script_failure(7, "ERROR: no such package\n");
        let inv = invocation(&[command, "--", "--test_filter=slots"]);
        let mut stderr_bytes = Vec::new();
        let run = harness.probe_streams(&inv, &[Some(0i32)], &mut Vec::new(), &mut stderr_bytes);
        let err = String::from_utf8(stderr_bytes).expect("stderr");
        assert_ne!(run.code, 0i32, "{command}: {err}");
        assert!(run.argv.is_empty(), "{command}: {run:?}");
        assert!(err.contains("query"), "{command}: {err}");
    }
}

#[test]
fn filter_kind_query_forwards_only_fetch_options() {
    for command in ["test", "coverage"] {
        let harness = Harness::new("wf-rust-filter-options");
        harness.query.script_stdout(&queried_rules(&[(
            "//cli:dx_cli_test",
            "_rust_forward_test",
            None,
            None,
        )]));
        let inv = invocation(&[
            command,
            "--",
            "--test_filter=slots",
            "--config=ci",
            "--override_repository=foo=/x",
            "--repo_env=K=V",
            "--test_tag_filters=unit",
            "--platforms=//:x",
        ]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        let queries = harness.query.calls.borrow();
        assert_eq!(queries.len(), 1, "{command}: {queries:?}");
        for query in queries.iter() {
            for kept in [
                "--override_repository=foo=/x",
                "--repo_env=K=V",
                "--config=ci",
            ] {
                assert!(query.contains(&kept.to_owned()), "{kept}: {query:?}");
            }
            for dropped in [
                "--test_filter=slots",
                "--test_tag_filters=unit",
                "--platforms=//:x",
            ] {
                assert!(!query.contains(&dropped.to_owned()), "{dropped}: {query:?}");
            }
            assert!(
                !query.iter().any(|arg| arg.starts_with("--config=dx_")),
                "{query:?}"
            );
        }
        let argv = &run.argv[0];
        assert!(argv.contains(&"--config=ci".to_owned()), "{argv:?}");
        assert!(argv.contains(&"--test_arg=slots".to_owned()), "{argv:?}");
    }
}

#[test]
fn filter_with_a_conflicting_build_mode_still_exits_usage() {
    let harness = Harness::new("wf-rust-filter-conflict");
    harness
        .query
        .script_stdout(&queried_rules(&[("//pkg:unit", "py_test", None, None)]));
    let inv = invocation(&["test", "--", "--test_filter=x", "--config=dx_build_release"]);
    let mut stderr_bytes = Vec::new();
    let run = harness.probe_streams(&inv, &[Some(0i32)], &mut Vec::new(), &mut stderr_bytes);
    let err = String::from_utf8(stderr_bytes).expect("stderr");
    assert_eq!(run.code, 2i32, "{err}");
    assert!(err.contains("config"), "{err}");
    assert!(run.argv.is_empty(), "{run:?}");
}

#[test]
fn filter_stays_a_bazel_option_for_mixed_or_empty_selections() {
    for kinds in [
        queried_rules(&[
            ("//cli:unit", "_rust_forward_test", None, None),
            ("//py:unit", "py_test", None, None),
        ]),
        queried_rules(&[("//py:unit", "py_test", None, None)]),
        String::new(),
    ] {
        let harness = Harness::new("wf-mixed-filter");
        harness.query.script_stdout(&kinds);
        let inv = invocation(&["test", "--", "--test_filter", "unit"]);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        let argv = &run.argv[0];
        assert!(
            !argv.iter().any(|arg| arg.starts_with("--test_arg")),
            "{kinds:?}: {argv:?}"
        );
        assert!(argv.contains(&"--test_filter".to_owned()), "{argv:?}");
    }
    let harness = Harness::new("wf-no-filter");
    let inv = invocation(&["test", "--", "--jobs=2"]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    assert!(harness.query.calls.borrow().is_empty());
    assert!(!run.argv[0].iter().any(|arg| arg.starts_with("--test_arg")));
}

#[test]
fn build_still_rejects_test_binary_args() {
    let harness = Harness::new("wf-build-test-args");
    let (code, _, err) = harness.run(&["build", "--", "--test_arg=--exact"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("test_arg"), "{err}");
}
