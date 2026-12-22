use crate::test_support::Harness;
use dx_cli_testing::{graph_rule, graph_rule_of_kind, invocation};
use dx_plan::resolve::rule_graph::QUERY_FLAGS;

#[test]
fn a_users_execution_log_flag_reaches_bazel() {
    let harness = Harness::new("build-own-exec-log");
    let flag = "--execution_log_compact_file=/tmp/l";
    let inv = invocation(&["build", "--", flag]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    assert_eq!(run.code, 0i32, "{run:?}");
    assert!(run.argv[0].contains(&flag.to_owned()), "{:?}", run.argv);
    assert!(!harness.workspace.join(".dx/local/explain").exists());
}

#[test]
fn build_mode_flags_reach_bazel_argv() {
    for (words, flag) in [
        (vec!["build"], "--config=dx_build_dev"),
        (vec!["build", "--debug"], "--config=dx_build_debug"),
        (vec!["build", "--release"], "--config=dx_build_release"),
    ] {
        let harness = Harness::new("build-profile");
        let inv = invocation(&words);
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        assert_eq!(run.code, 0i32, "{words:?}");
        assert_eq!(run.argv.len(), 1, "{words:?}");
        assert!(
            run.argv[0].contains(&flag.to_owned()),
            "{words:?} argv missing {flag}: {:?}",
            run.argv
        );
    }
}

#[test]
fn build_forwards_consumer_configs_and_rejects_conflicting_dx_build_mode() {
    let harness = Harness::new("build-consumer-config");
    let inv = invocation(&["build", "--", "--config=ci", "--config=sanitizer"]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    assert_eq!(run.code, 0i32, "{run:?}");
    assert_eq!(run.argv.len(), 1, "{run:?}");
    let argv = &run.argv[0];
    let dev = argv
        .iter()
        .position(|arg| arg == "--config=dx_build_dev")
        .expect("profile reaches bazel");
    let ci = argv
        .iter()
        .position(|arg| arg == "--config=ci")
        .expect("consumer config reaches bazel");
    let sanitizer = argv
        .iter()
        .position(|arg| arg == "--config=sanitizer")
        .expect("consumer config reaches bazel");
    assert!(dev < ci && ci < sanitizer, "{argv:?}");
    let conflicting = Harness::new("build-conflicting-config");
    let (code, _, err) = conflicting.run(&["build", "--", "--config=dx_build_release"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("config"), "{err}");
}

#[test]
fn startup_options_reach_query_and_build_argv() {
    let harness = Harness::new("wf-startup");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
    let inv = invocation(&[
        "build",
        "--bazel-startup-option=--output_base=/tmp/a",
        "--bazel-startup-option=--output_user_root=/tmp/b",
        "pkg/a.py",
    ]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    assert_eq!(run.code, 0i32, "{run:?}");
    let queries = harness.query.calls.borrow();
    assert_eq!(queries.len(), 1, "one rule graph query");
    let mut expected: Vec<String> = [
        "bazel",
        "--nohome_rc",
        "--nosystem_rc",
        "--output_base=/tmp/a",
        "--output_user_root=/tmp/b",
        "query",
    ]
    .map(str::to_owned)
    .into();
    expected.extend(QUERY_FLAGS.map(str::to_owned));
    assert_eq!(
        queries[0].split_last().map(|(_, flags)| flags),
        Some(expected.as_slice())
    );
    assert_eq!(run.argv.len(), 1, "{run:?}");
    let build = &run.argv[0];
    let verb = build
        .iter()
        .position(|arg| arg == "build")
        .expect("build verb");
    assert_eq!(
        &build[..verb],
        &[
            "bazel".to_owned(),
            "--nohome_rc".to_owned(),
            "--nosystem_rc".to_owned(),
            "--output_base=/tmp/a".to_owned(),
            "--output_user_root=/tmp/b".to_owned(),
        ]
    );
}

#[test]
fn invalid_startup_options_fail_before_launch() {
    let harness = Harness::new("wf-startup-bad");
    let (code, _, err) = harness.run(&["build", "--bazel-startup-option=--jobs=4", "//app:bin"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("\"jobs\""), "{err}");
    assert!(harness.query.calls.borrow().is_empty());
}

#[test]
fn file_scope_selection_reads_tests_from_the_graph() {
    let harness = Harness::new("wf-test-selection");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
        graph_rule_of_kind("//pkg:sibling", "py_test", &["//pkg:b.py"], &[]),
    ]);
    let inv = invocation(&["test", "pkg/a.py", "--", "--platforms=//:x"]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    let queries = harness.query.calls.borrow();
    assert_eq!(queries.len(), 1, "only the rule graph: {queries:?}");
    assert_eq!(queries[0][3], "query", "ownership stays unconfigured");
    for dropped in ["--platforms=//:x", "--config=dx_build_dev"] {
        assert!(
            !queries[0].contains(&dropped.to_owned()),
            "the graph query ignores configuration: {queries:?}"
        );
    }
    assert_eq!(run.argv.len(), 1, "{run:?}");
    let argv = &run.argv[0];
    for test in ["//pkg:unit", "//pkg:sibling"] {
        assert!(argv.contains(&test.to_owned()), "{test}: {argv:?}");
    }
    assert!(argv.contains(&"--platforms=//:x".to_owned()), "{argv:?}");
    assert!(
        argv.contains(&"--config=dx_build_dev".to_owned()),
        "{argv:?}"
    );
}

#[test]
fn file_scope_conflicting_build_mode_is_pre_exec() {
    let harness = Harness::new("wf-test-conflict");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule_of_kind("//pkg:unit", "py_test", &["//pkg:lib"], &[]),
    ]);
    let (code, _, err) = harness.run(&["test", "pkg/a.py", "--", "--config=dx_build_release"]);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("config"), "{err}");
}
