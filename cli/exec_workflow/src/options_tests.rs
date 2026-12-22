use crate::test_support::Harness;
use dx_cli_testing::{graph_rule, graph_rule_of_kind, invocation};
use dx_plan::plan::platform_option;
use dx_plan::resolve::rule_graph::QUERY_FLAGS;
use dx_testing::cli;

#[test]
fn a_users_execution_log_flag_reaches_bazel() {
    let harness = Harness::new("build-own-exec-log");
    let flag = "--execution_log_compact_file=/tmp/l";
    let inv = invocation(&["build", "--", flag]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    assert_eq!(run.code, 0i32, "{run:?}");
    assert!(run.argv[0].contains(&flag.to_owned()), "{:?}", run.argv);
    assert!(!harness.workspace.join(".cache/dx/explain").exists());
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

fn listing(target: &str, platforms: &[&str]) -> String {
    serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": target,
            "ruleClass": "rust_binary",
            "attribute": [{"name": "platforms", "stringListValue": platforms}],
        },
    })
    .to_string()
}

fn three_platforms(name: &str) -> Harness {
    let harness = Harness::new(name);
    harness.query.script_graph(&[
        listing("//a:app", &["android_arm64", "ios_arm64", "web_wasm32"]),
        listing("//b:app", &["android_arm64", "web_wasm32"]),
    ]);
    harness
}

fn labels(argv: &[String]) -> Vec<&str> {
    argv.iter()
        .map(String::as_str)
        .filter(|arg| arg.starts_with("//"))
        .collect()
}

#[test]
fn all_platforms_runs_one_more_build_for_each_other_listed_platform() {
    let harness = three_platforms("all-platforms");
    let inv = invocation(&[
        "build",
        "--all-platforms",
        "--output=text",
        "--",
        "--jobs=4",
    ]);
    let run = harness.probe_with(&inv, &[Some(0i32), Some(0i32), Some(0i32)]);
    assert_eq!(run.code, 0i32, "{run:?}");
    let [host, ios, web] = run.argv.as_slice() else {
        panic!("{:?}", run.argv);
    };
    assert_eq!(labels(host), ["//..."]);
    assert!(
        !host.iter().any(|arg| arg.starts_with("--platforms=")),
        "{host:?}"
    );
    for (argv, platform, targets) in [
        (ios, "ios_arm64", ["//a:app"].as_slice()),
        (web, "web_wasm32", &["//a:app", "//b:app"]),
    ] {
        assert!(argv.contains(&platform_option(platform)), "{argv:?}");
        assert!(argv.contains(&"--jobs=4".to_owned()), "{argv:?}");
        assert_eq!(labels(argv), targets, "{platform}");
        assert!(
            run.out.contains(&format!("(platform {platform})")),
            "{}",
            run.out
        );
    }
}

#[test]
fn all_platforms_stops_at_the_first_failed_platform() {
    for (codes, wanted) in [
        ([Some(1i32), Some(0i32), Some(0i32)], 1usize),
        ([Some(0i32), Some(1i32), Some(0i32)], 2usize),
    ] {
        let harness = three_platforms("all-platforms-stop");
        let inv = invocation(&["build", "--all-platforms", "--output=json"]);
        let run = harness.probe_with(&inv, &codes);
        assert_eq!(run.code, 1i32, "{run:?}");
        assert_eq!(run.argv.len(), wanted, "{:?}", run.argv);
        let events = cli::json_events(&run.out);
        for kind in ["command_started", "command_finished"] {
            assert_eq!(
                cli::events_of_kind(&events, kind).len(),
                1,
                "{kind}: {}",
                run.out
            );
        }
        let named = cli::event(&events, "error")["message"]
            .as_str()
            .is_some_and(|message| message.contains("ios_arm64"));
        assert_eq!(named, wanted == 2, "{}", run.out);
    }
}

#[test]
fn all_platforms_names_the_platform_that_skipped_targets() {
    let harness = Harness {
        raw_bep: Some(vec![
            serde_json::json!({
                "id": {"targetCompleted": {"label": "//a:app"}},
                "aborted": {"reason": "SKIPPED"},
            })
            .to_string(),
        ]),
        ..three_platforms("all-platforms-skipped")
    };
    let (code, out, _) = harness.run(&["build", "--all-platforms", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = cli::json_events(&out);
    let messages: Vec<&str> = cli::events_of_kind(&events, "notice")
        .into_iter()
        .filter(|notice| notice["code"] == "targets_skipped")
        .filter_map(|notice| notice["message"].as_str())
        .collect();
    let [host, ios, web] = messages.as_slice() else {
        panic!("{messages:?}");
    };
    assert!(host.contains("this platform"), "{host}");
    assert!(ios.contains("ios_arm64"), "{ios}");
    assert!(web.contains("web_wasm32"), "{web}");
    assert_eq!(cli::events_of_kind(&events, "command_finished").len(), 1);
}

#[test]
fn a_failed_platforms_query_builds_nothing() {
    let harness = Harness::new("all-platforms-query");
    harness.query.script_failure(2i32, "ERROR: no such package");
    let inv = invocation(&["build", "--all-platforms"]);
    let run = harness.probe_with(&inv, &[]);
    assert_ne!(run.code, 0i32, "{run:?}");
    assert!(run.argv.is_empty(), "{:?}", run.argv);
}
