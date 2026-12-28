#[cfg(unix)]
use dx_error::code::ErrorCode;
use super::test_support::invocation;
use super::test_support::{
    Harness, RENDERED_E0308, applied_change, change_effects, cut_off_bep, event, event_kinds,
    events_of_kind, failed_action, graph_rule, intended_witness, json_events, patch_paths,
    refused_change, stderr_diagnostics, stderr_file,
};
use dx_digest::blake3 as digest;
use dx_exec_core::common::PhaseEffects;
use dx_exec_core::common::PhaseKind;
use dx_exec_core::common::PhaseRun;
use dx_plan::resolve::rule_graph::query_flags;
use dx_testing::cli;
use quality_result::proto;
use quality_result::proto::FileSnapshot;
#[cfg(unix)]
use std::ffi::OsString;
use std::fs;

const CLIPPY_NOTICE: &str = "checked only the owners of tools/workspace/clippy.toml; run `dx check` to re-check everything that reads it";

fn error_codes(out: &str) -> Vec<String> {
    events_of_kind(&json_events(out), "error")
        .into_iter()
        .filter_map(|error| error["code"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_clean_lint_succeeds_with_or_without_bazel_options() {
    for words in [
        &["lint", "//...", "--output=text"][..],
        &["lint", "--output=text", "--", "--jobs=4"],
    ] {
        let mut harness = Harness::new("check-clean");
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        let (code, out, err) = harness.run(words);
        assert_eq!(
            (code, cli::plan_summaries(&out), lines(&err)),
            (
                0i32,
                vec![("lint analysis", "//...")],
                vec!["no findings in 1 target(s)"]
            ),
            "{words:?}: {out}"
        );
    }
}

#[test]
fn a_quiet_clean_lint_prints_nothing() {
    let mut harness = Harness::new("check-clean-quiet");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "//...", "--output=text", "--quiet"]);
    assert_eq!((code, out.as_str(), err.as_str()), (0i32, "", ""));
}

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

#[test]
fn check_mode_fails_on_replacement_without_diagnostics() {
    let mut harness = Harness::new("check-replacement-only");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    let (code, out, _) = harness.run(&["lint", "--output=text"]);
    assert_eq!(
        (code, cli::plan_summaries(&out)),
        (1i32, vec![("lint analysis", "//...")])
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "check mode must launch Bazel exactly once"
    );
}

#[test]
fn default_reports_findings_without_writing() {
    for command in ["lint", "typecheck", "format"] {
        let default = Harness::umbrella_findings(&format!("default-check-{command}"));
        let (default_code, default_out, _) = default.run(&[command, "--output=text"]);
        assert_eq!(
            (default_code, lines(&default_out)),
            (
                1i32,
                vec![
                    format!("Running {command} analysis for //...").as_str(),
                    "src/a.py:1:1: warning: unused [lint-tool/rule] (fixable)"
                ]
            ),
            "{command}"
        );
        {
            let harness = &default;
            assert_eq!(
                fs::read(harness.workspace.join("src/a.py")).expect("source"),
                b"x = 1\n",
                "{command} leaves bytes untouched"
            );
            assert_eq!(
                harness.seen_env.borrow().len(),
                1,
                "{command} must launch Bazel exactly once"
            );
        }
    }
}

#[test]
fn apply_mode_applies_once_and_hides_fixed_findings() {
    for (command, launches) in [("lint", 2usize), ("typecheck", 1), ("format", 1)] {
        let harness = Harness::umbrella_findings(&format!("apply-once-{command}"));
        let (code, out, _) = harness.run(&[command, "--apply", "--output=text"]);
        assert_eq!(code, 0i32, "{command} apply must succeed");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"y = 1\n",
            "{command} must apply the candidate"
        );
        assert_eq!(
            lines(&out),
            [
                format!("Running {command} analysis for //..."),
                "Applied: src/a.py".to_owned(),
                "Applied 1 file(s).".to_owned()
            ],
            "{command}"
        );
        assert_eq!(
            harness.seen_env.borrow().len(),
            launches,
            "only lint fixes need a build that proves the files still build: {command}"
        );
    }
}

#[test]
fn a_stream_without_bazels_last_event_never_reads_clean() {
    let mut harness = Harness::new("unterminated");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness.unterminated_bep = true;
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let incomplete = events_of_kind(&events, "error")
        .into_iter()
        .find(|error| error["code"] == "incomplete_results")
        .expect("incomplete_results");
    assert_eq!(
        incomplete["message"],
        serde_json::json!("build events ended before Bazel's last event")
    );
    let finished = event(&events, "command_finished");
    assert_eq!(finished["results_complete"], serde_json::json!(false));
    let (code_6, out_6, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code_6, 1i32);
    assert_eq!(error_codes(&out_6), ["incomplete_results"], "{out_6}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n",
        "missing evidence never authorizes an edit"
    );
}

#[test]
fn failed_target_prevents_mutation() {
    let harness = Harness {
        fail_target: true,
        ..Harness::new("partial")
    };
    harness.write_source("src/a.py", "x = 1\n");
    let (code, _, _) = harness.run(&["lint", "--apply", "--output=text"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
}

#[test]
fn json_mode_emits_lifecycle_with_counts() {
    let harness = Harness::umbrella_findings("json");
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32);
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(
        kinds,
        vec![
            "command_started",
            "diagnostic",
            "change",
            "notice",
            "command_finished"
        ]
    );
    let finished = events.last().expect("finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(true));
    assert_eq!(
        finished["diagnostics"],
        serde_json::json!({"info": 0i32, "warning": 1i32, "error": 0i32})
    );
    assert_eq!(
        finished["changes"],
        serde_json::json!({"create": 0i32, "modify": 1i32})
    );
}

#[test]
fn diff_mode_emits_patch_only() {
    let harness = Harness::umbrella_findings("diff");
    let (code, out, _) = harness.run(&["lint", "--diff"]);
    assert_eq!(code, 1i32);
    assert_eq!(out, a_to_y_patch());
}

fn a_to_y_patch() -> String {
    dx_diff::render_patch(&[dx_diff::FilePatch {
        candidate: "y = 1\n",
        kind: dx_diff::PatchKind::Modify,
        original: "x = 1\n",
        path: "src/a.py",
    }])
    .expect("patch")
}

#[test]
fn diff_mode_with_unsafe_prints_patch_and_writes_nothing() {
    for flags in [&["lint", "--diff"][..], &["lint", "--diff", "--unsafe"][..]] {
        let harness = Harness::umbrella_findings("diff-unsafe");
        let (code, out, _) = harness.run(flags);
        assert_eq!(code, 1i32, "{flags:?}");
        assert_eq!(out, a_to_y_patch(), "{flags:?}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"x = 1\n",
            "{flags:?}"
        );
    }
}

#[test]
fn sarif_file_report_writes_after_validation() {
    let mut harness = Harness::new("sarif");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![Harness::diagnostic("unused", false)], vec![]),
    ));
    let (code, out, _) = harness.run(&["lint", "--output=text", "--report=sarif=out.sarif"]);
    assert_eq!(
        (code, lines(&out)),
        (
            1i32,
            vec![
                "Running lint analysis for //...",
                "src/a.py:1:1: warning: unused [lint-tool/rule]",
                "Wrote sarif report to out.sarif."
            ]
        )
    );
    let document = fs::read(harness.workspace.join("out.sarif")).expect("sarif");
    let parsed: serde_json::Value = serde_json::from_slice(&document).expect("JSON");
    assert_eq!(parsed["version"], serde_json::json!("2.1.0"));
    assert_eq!(
        parsed["runs"][0]["results"][0]["level"],
        serde_json::json!("warning")
    );
}

#[test]
fn conflicting_user_option_fails_before_execution() {
    let harness = Harness::new("conflict");
    let (code, _, err) = harness.run(&["lint", "--", "--nokeep_going"]);
    assert_eq!(
        (code, stderr_diagnostics(&err)),
        (
            2i32,
            vec![(
                "conflicting_option",
                "--nokeep_going conflicts with required workflow policy"
            )]
        )
    );
}

#[test]
fn file_scope_resolves_to_owners_before_planning() {
    let harness = Harness::new("file-scope");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:extra", &["//pkg:a.py"], &[]),
    ]);
    harness.query.stand_sources(0, &["//pkg:a.py"]);
    let (code, out, _) = harness.run(&["lint", "pkg/a.py"]);
    assert_eq!(
        (code, cli::plan_summaries(&out)),
        (0i32, vec![("lint analysis", "//pkg:extra //pkg:lib")])
    );
    let calls = harness.query.calls.borrow();
    let graphs = calls
        .iter()
        .filter(|argv| {
            argv.windows(query_flags().len())
                .any(|flags| flags.iter().eq(query_flags().iter()))
        })
        .count();
    assert_eq!(graphs, 1, "one rule graph query: {calls:?}");
}

#[test]
fn file_scope_checks_the_test_that_compiles_its_library() {
    let test = serde_json::json!({"type": "RULE", "rule": {
        "name": "//pkg:lib_test",
        "ruleClass": "rust_test",
        "ruleInput": ["//pkg:lib"],
        "attribute": [{"name": "crate", "stringValue": "//pkg:lib"}],
    }});
    for command in ["lint", "check"] {
        let harness = Harness::new(&format!("file-scope-crate-{command}"));
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/a.rs", "pub fn a() {}\n");
        harness.query.script_graph(&[
            graph_rule("//pkg:lib", &["//pkg:a.rs"], &[]),
            test.to_string(),
        ]);
        harness.query.stand_sources(0, &["//pkg:a.rs"]);
        let (_, out, err) = harness.run(&[command, "pkg/a.rs"]);
        assert!(
            cli::plan_summaries(&out).contains(&("lint analysis", "//pkg:lib //pkg:lib_test")),
            "{command}: {out}{err}"
        );
        assert!(!err.contains("files_unchecked"), "{command}: {out}{err}");
    }
}

fn filegroup_only_harness(name: &str) -> Harness {
    let harness = Harness::new(name);
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.rs", "pub fn a() {}\n");
    harness.query.script_graph(&[cli::graph_rule_of_kind(
        "//pkg:sources",
        "filegroup",
        &["//pkg:a.rs"],
        &[],
    )]);
    harness.query.stand_sources(0, &[]);
    harness
}

const UNMET: &str = "target platform (@@//p:linux) didn't satisfy constraint @@//os:windows";

fn incompatible_harness(name: &str, compatible: &[&str]) -> Harness {
    let harness = Harness::new(name);
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    let owners = [&["//pkg:win"], compatible].concat();
    let rules: Vec<String> = owners
        .iter()
        .map(|owner| cli::graph_rule_from(owner, "@@//python:defs.bzl%py_library", &["//pkg:a.py"]))
        .collect();
    harness.query.script_graph(&rules);
    let source = serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": "//pkg:a.py"}});
    harness
        .query
        .stand_records(0, &[cli::graph_stdout(&rules), source.to_string()]);
    let mut events: Vec<String> = owners
        .iter()
        .map(|owner| {
            serde_json::json!({
                "id": {"targetConfigured": {"label": owner}},
                "configured": {"targetKind": "py_library rule"},
            })
            .to_string()
        })
        .collect();
    events.push(
        serde_json::json!({
            "id": {"targetCompleted": {"label": "//pkg:win", "configuration": {"id": "c1"}}},
            "aborted": {
                "reason": "SKIPPED",
                "description": format!("Target //pkg:win is incompatible.\n    //pkg:win   <-- {UNMET}"),
            },
        })
        .to_string(),
    );
    Harness {
        raw_bep: Some(events),
        ..harness
    }
}

#[test]
fn a_named_file_whose_targets_do_not_fit_the_platform_is_named_with_the_reason() {
    let message = format!(
        "dx did not check pkg/a.py, because no target that lists it fits the platform: //pkg:win: {UNMET}"
    );
    for (row, (words, compatible, want)) in [
        (&["lint", "pkg/a.py"][..], &[][..], 1),
        (&["typecheck", "pkg/a.py"], &[], 1),
        (&["lint", "pkg/a.py"], &["//pkg:any"], 0),
        (&["lint", "//pkg:win"], &[], 0),
    ]
    .into_iter()
    .enumerate()
    {
        for output in ["text", "json"] {
            let harness = incompatible_harness(&format!("unfit-{row}-{output}"), compatible);
            let format = format!("--output={output}");
            let (code, out, err) = harness.run(&[words, &[format.as_str()]].concat());
            assert_eq!(code, 0i32, "{words:?}: {out}{err}");
            if output == "text" {
                let line = format!("dx: files_unchecked: {message}\n");
                assert_eq!(err.matches(&line).count(), want, "{words:?}: {out}{err}");
                continue;
            }
            let events = json_events(&out);
            let notices: Vec<_> = events_of_kind(&events, "notice")
                .into_iter()
                .filter(|notice| notice["code"] == "files_unchecked")
                .map(|notice| (&notice["scope"], &notice["labels"], &notice["message"]))
                .collect();
            assert_eq!(
                notices,
                vec![
                    (
                        &serde_json::json!(["pkg/a.py"]),
                        &serde_json::json!(["//pkg:win"]),
                        &serde_json::json!(message)
                    );
                    want
                ],
                "{words:?}: {out}{err}"
            );
        }
    }
}

#[test]
fn a_file_that_no_selected_target_checks_is_named_with_the_scope_that_covers_it() {
    for (row, words) in [
        &["lint", "pkg/a.rs", "--output=text"][..],
        &["lint", "pkg/a.rs", "--quiet"],
        &["check", "pkg/a.rs", "--output=text"],
    ]
    .into_iter()
    .enumerate()
    {
        let harness = filegroup_only_harness(&format!("unchecked-text-{row}"));
        let (_, out, err) = harness.run(words);
        assert_eq!(
            err.matches("dx: files_unchecked: ").count(),
            1,
            "{words:?}: {out}{err}"
        );
        assert!(
            err.contains("dx reports nothing about them: pkg/a.rs\nnext: run `dx check //...` "),
            "{words:?}: {out}{err}"
        );
        assert!(
            harness
                .query
                .calls
                .borrow()
                .iter()
                .flatten()
                .all(|arg| !arg.contains("//...")),
            "{words:?} loads only the package of the file"
        );
    }
}

#[test]
fn json_names_a_file_that_no_selected_target_checks() {
    let harness = filegroup_only_harness("unchecked-json");
    let (_, out, err) = harness.run(&["lint", "pkg/a.rs", "--output=json"]);
    let events = json_events(&out);
    let notices = events_of_kind(&events, "notice");
    assert_eq!(notices.len(), 1, "{out}{err}");
    assert_eq!(notices[0]["code"], "files_unchecked", "{out}{err}");
    assert_eq!(notices[0]["severity"], "warning", "{out}{err}");
    assert_eq!(
        notices[0]["scope"],
        serde_json::json!(["pkg/a.rs"]),
        "{out}{err}"
    );
    assert!(
        notices[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("`dx check //...`")),
        "{out}{err}"
    );
}

#[test]
fn a_file_scope_reports_and_fixes_every_file_of_its_owning_target() {
    let sources = ["//pkg:clippy.toml", "//pkg:src/lib.rs", "//pkg:src/main.rs"];
    for (row, (command, scope, apply)) in [
        ("lint", "pkg/src/main.rs", false),
        ("lint", "pkg/src/main.rs", true),
        ("lint", "pkg/clippy.toml", false),
        ("lint", "pkg/clippy.toml", true),
        ("check", "pkg/src/main.rs", false),
        ("check", "pkg/src/main.rs", true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut harness = Harness::new(&format!("owning-target-{row}"));
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/clippy.toml", "");
        harness.write_source("pkg/src/lib.rs", "pub fn a() {}\n");
        harness.write_source("pkg/src/main.rs", "fn main() {}\n");
        harness
            .query
            .script_graph(&[graph_rule("//pkg:lib", &sources, &[])]);
        harness.query.stand_sources(0, &sources);
        let fix = harness.replacement_in("pkg/src/lib.rs", b"P");
        let result = harness.paths_result(&["pkg/src/lib.rs"], vec![fix]);
        drop(harness.results.insert("//pkg:lib".to_owned(), result));
        let mode = if apply { "default" } else { "check" };
        harness.intended = Some(intended_witness(mode, true, "", ""));
        let mut words = vec![command, scope, "--output=json"];
        if apply {
            words.push("--apply");
        }
        let (_, out, err) = harness.run(&words);
        let case = format!("{command} {scope} apply={apply}: {out}{err}");
        let events = json_events(&out);
        let changes = events_of_kind(&events, "change");
        assert!(
            changes
                .iter()
                .all(|change| change["path"] == serde_json::json!("pkg/src/lib.rs")),
            "{case}"
        );
        let (effect, lib) = if apply {
            ("applied", "Pub fn a() {}\n")
        } else {
            ("proposed", "pub fn a() {}\n")
        };
        assert!(
            changes
                .iter()
                .any(|change| change["effect"] == serde_json::json!(effect)),
            "{case}"
        );
        assert_eq!(
            fs::read_to_string(harness.workspace.join("pkg/src/lib.rs")).expect("source"),
            lib,
            "{case}"
        );
        if !apply {
            let diagnostics = events_of_kind(&events, "diagnostic");
            assert!(
                diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic["path"] == serde_json::json!("pkg/src/lib.rs")),
                "{case}"
            );
        }
    }
}

#[test]
fn workspace_clippy_config_without_an_owner_is_refused() {
    let harness = Harness::new("workspace-clippy-config-scope");
    harness.write_source(
        ".bazelrc",
        "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
    );
    harness.write_source("tools/workspace/BUILD.bazel", "");
    harness.write_source("tools/workspace/clippy.toml", "");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/src/lib.rs", "pub fn a() {}\n");
    for _query in ["the file's package", "the workspace"] {
        harness
            .query
            .script_graph(&[graph_rule("//pkg:lib", &["//pkg:src/lib.rs"], &[])]);
    }
    let (code, out, err) = harness.run(&["lint", "tools/workspace/clippy.toml", "--output=json"]);
    assert_eq!(
        (code, error_codes(&out)),
        (2i32, vec!["no_owner".to_owned()]),
        "{out}{err}"
    );
    assert_eq!(
        cli::next_steps(&err),
        ["check the target or path scope and run the command again."],
        "nothing was checked, so no owner notice: {out}{err}"
    );
}

fn bound_clippy_harness(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source(
        ".bazelrc",
        "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
    );
    harness.write_source("tools/workspace/BUILD.bazel", "");
    harness.write_source("tools/workspace/clippy.toml", "");
    harness.write_source("tools/workspace/src/lib.rs", "pub fn a() {}\n");
    harness.query.script_graph(&[graph_rule(
        "//tools/workspace:lib",
        &[
            "//tools/workspace:clippy.toml",
            "//tools/workspace:src/lib.rs",
        ],
        &[],
    )]);
    harness.query.stand_sources(
        0,
        &[
            "//tools/workspace:clippy.toml",
            "//tools/workspace:src/lib.rs",
        ],
    );
    drop(harness.results.insert(
        "//tools/workspace:lib".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    harness
}

#[test]
fn bound_clippy_config_with_an_owner_checks_it_and_prints_the_notice() {
    let harness = bound_clippy_harness("bound-clippy-owned");
    let (code, out, err) = harness.run(&["lint", "tools/workspace/clippy.toml", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        cli::plan_summaries(&out),
        [("lint analysis", "//tools/workspace:lib")],
        "{out}{err}"
    );
    assert_eq!(cli::next_steps(&err), [CLIPPY_NOTICE], "{out}{err}");
}

#[test]
fn json_starts_the_command_before_the_bound_config_notice() {
    let harness = bound_clippy_harness("bound-clippy-json");
    let (code, out, err) = harness.run(&["lint", "tools/workspace/clippy.toml", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    assert_eq!(
        event_kinds(&events)[..2],
        ["command_started", "notice"],
        "{out}{err}"
    );
    assert_eq!(events[1]["code"], "config_readers_unchecked", "{out}{err}");
}

#[test]
fn quiet_hides_the_bound_config_notice() {
    let harness = bound_clippy_harness("bound-clippy-quiet");
    let (code, out, err) = harness.run(&["lint", "tools/workspace/clippy.toml", "--quiet"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(cli::next_steps(&err), Vec::<&str>::new(), "{out}{err}");
}

#[test]
fn a_directory_or_here_scope_plans_a_pattern_without_an_owner_query() {
    let cases = [
        ("dir-scope", &["lint", "src"][..], ""),
        ("here-scope", &["lint", "--here"], "src"),
        ("here-root", &["lint", "--here"], ""),
    ];
    let actual: Vec<(&str, i32, Vec<String>, Vec<String>)> = cases
        .iter()
        .map(|&(name, words, cwd)| {
            let mut harness = Harness::new(name);
            harness.write_source("src/BUILD.bazel", "");
            harness.write_source("src/a.py", "x = 1\n");
            harness.query.stand_sources(0, &["//src:a.py"]);
            if !cwd.is_empty() {
                harness.cwd = harness.workspace.join(cwd);
            }
            let (code, out, _) = harness.run(words);
            let scope = cli::plan_summaries(&out)
                .into_iter()
                .map(|summary| summary.1.to_owned())
                .collect();
            (
                name,
                code,
                scope,
                harness.query.expressions.borrow().clone(),
            )
        })
        .collect();
    let expected: Vec<(&str, i32, Vec<String>, Vec<String>)> = [
        ("dir-scope", "//src/..."),
        ("here-scope", "//src/..."),
        ("here-root", "//..."),
    ]
    .into_iter()
    .map(|(name, scope)| {
        let queried = if name == "here-root" {
            vec![]
        } else {
            vec![format!("set(\"{scope}\")")]
        };
        (name, 0i32, vec![scope.to_owned()], queried)
    })
    .collect();
    assert_eq!(actual, expected);
}

#[test]
fn a_missing_or_external_scope_fails_before_any_query() {
    let actual: Vec<(&str, i32, String, usize)> = ["nope.py", "@repo//pkg/..."]
        .into_iter()
        .map(|scope| {
            let harness = Harness::new("bad-scope");
            let (code, _, err) = harness.run(&["lint", scope]);
            let calls = harness.query.calls.borrow().len();
            (scope, code, err, calls)
        })
        .collect();
    let next = format!(
        "{}\nnext: check the target or path scope and run the command again.\n",
        ErrorCode::InvalidScope.explanation()
    );
    assert_eq!(
        actual,
        [
            (
                "nope.py",
                2i32,
                format!(
                    "dx: invalid_scope: unknown path \"nope.py\": no such file or directory under the workspace; paths are relative to the workspace root, not the current directory\n{next}"
                ),
                0
            ),
            (
                "@repo//pkg/...",
                2i32,
                format!(
                    "dx: invalid_scope: unsupported scope \"@repo//pkg/...\": workflow commands accept main-workspace labels, patterns, files, and directories only\n{next}"
                ),
                0
            ),
        ]
    );
}

#[test]
fn undecodable_artifact_marks_collection_incomplete() {
    let mut harness = Harness::new("undecodable");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        b"not-a-validated-result".to_vec(),
    ));
    let (code, _, _) = harness.run(&["lint", "--apply", "--output=text"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
}

#[test]
fn undecodable_sibling_blocks_valid_mutation() {
    let mut harness = Harness::umbrella_findings("partial-undecodable");
    drop(harness.results.insert(
        "//other:corpus".to_owned(),
        b"not-a-validated-result".to_vec(),
    ));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        change_effects(&out),
        [refused_change("src/a.py", "incomplete_collection")]
    );
    assert_eq!(
        harness.seen_env.borrow().len(),
        1,
        "partial undecodable collection must launch Bazel exactly once, no rerun"
    );
}

#[test]
fn launch_failure_in_json_mode_emits_error_events() {
    let harness = Harness {
        io_error: true,
        ..Harness::new("launch-json")
    };
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32);
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds, vec!["command_started", "error", "command_finished"]);
    assert_eq!(error_codes(&out), ["launch_failed"]);
    let finished = events.last().expect("finished");
    assert_eq!(finished["exit_code"], serde_json::json!(1i32));
    assert_eq!(finished["results_complete"], serde_json::json!(false));
}

#[test]
fn signalled_bazel_is_operational() {
    let harness = Harness {
        signalled: true,
        ..Harness::new("signalled")
    };
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(error_codes(&out), ["bazel_signalled"], "{out}");
}

#[test]
fn garbled_bep_line_is_incomplete_results() {
    let harness = Harness {
        bep_tail: cut_off_bep(r#"{"id":{"progress":{}},"progress":{}}"#),
        raw_bep: Some(Vec::new()),
        unterminated_bep: true,
        ..Harness::new("bad-bep")
    };
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(error_codes(&out), ["incomplete_results"], "{out}");
}

#[test]
fn missing_bep_file_is_operational() {
    let harness = Harness {
        skip_bep: true,
        ..Harness::new("missing-bep")
    };
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(error_codes(&out), ["unreadable_bep"], "{out}");
}

#[test]
#[cfg(unix)]
fn non_utf8_temp_path_is_operational() {
    use dx_cli::exec::execute;
    use std::os::unix::ffi::OsStringExt as _;
    use std::path::PathBuf;
    let harness = Harness::new("nonutf8-tmp");
    let mut raw = harness.temp.join("x").into_os_string().into_vec();
    raw.push(0xff);
    let temp = PathBuf::from(OsString::from_vec(raw));
    let invocation = invocation(&["lint", "--output=json"]);
    let runner = harness.runner();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut env = harness.env(&runner, &mut out, &mut err);
    env.temp_dir = &temp;
    let code = execute(&invocation, env);
    assert_eq!(code, 1i32);
    let out = String::from_utf8(out).expect("stdout");
    assert_eq!(error_codes(&out), ["unreadable_bep"], "{out}");
}

#[test]
fn failed_bazel_with_changes_skips_mutation() {
    let mut harness = Harness {
        bazel_code: 1,
        ..Harness::new("bazel-fails")
    };
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(
            vec![Harness::diagnostic("unused", true)],
            vec![harness.replacement(b"y")],
        ),
    ));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"x = 1\n"
    );
    assert_eq!(
        change_effects(&out),
        [refused_change("src/a.py", "incomplete_collection")]
    );
}

#[test]
fn terminal_diagnostics_map_with_terminal_snapshot() {
    let mut harness = Harness::new("terminal-diag");
    harness.write_source("src/a.py", "x = 1\n");
    let digest = digest(b"x = 1\n").to_vec();
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        Harness::result_full(
            vec![],
            vec![Harness::diagnostic("terminal unused", false)],
            vec![],
            vec![FileSnapshot {
                path: "src/a.py".to_owned(),
                digest,
            }],
        ),
    ));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    let events = json_events(&out);
    let diagnostics = events_of_kind(&events, "diagnostic");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["snapshot"], serde_json::json!("terminal"));
}

#[test]
fn diff_mode_lists_unapplied_changes_after_failed_bazel() {
    let mut harness = Harness {
        bazel_code: 1,
        ..Harness::new("bazel-fails-diff")
    };
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(
            vec![Harness::diagnostic("unused", true)],
            vec![harness.replacement(b"y")],
        ),
    ));
    let (code, out, _) = harness.run(&["lint", "--apply", "--diff"]);
    assert_eq!(code, 1i32);
    assert_eq!(patch_paths(&out), ["src/a.py"], "{out}");
}

#[test]
fn json_mode_lists_unapplied_changes_after_failed_bazel() {
    let mut harness = Harness {
        bazel_code: 1,
        ..Harness::new("bazel-fails-json")
    };
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(
            vec![Harness::diagnostic("unused", true)],
            vec![harness.replacement(b"y")],
        ),
    ));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    let events = json_events(&out);
    let finished = event(&events, "command_finished");
    assert_eq!(
        finished["changes"],
        serde_json::json!({"create": 0i32, "modify": 1i32, "applied": 0i32, "refused": 1i32})
    );
}

#[test]
fn stale_source_skips_mutation() {
    let mut harness = Harness::new("stale");
    harness.write_source("src/a.py", "x = 1\n");
    let bytes = harness.valid_result(
        vec![Harness::diagnostic("unused", true)],
        vec![harness.replacement(b"y")],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    harness.write_source("src/a.py", "z = 2\n");
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"z = 2\n"
    );
    assert_eq!(
        change_effects(&out),
        [refused_change("src/a.py", "stale_source")]
    );
}

#[test]
fn mixed_applied_and_not_applied_fail_together() {
    let mut harness = Harness::new("mixed-apply");
    harness.write_source("src/a.py", "x = 1\n");
    harness.write_source("src/b.py", "a = 1\n");
    let original_a = fs::read(harness.workspace.join("src/a.py")).expect("source");
    let original_b = fs::read(harness.workspace.join("src/b.py")).expect("source");
    let change_a = Harness::replacement_at(
        "src/a.py",
        digest(&original_a).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 1,
            replacement: b"y".to_vec(),
        }],
    );
    let change_b = Harness::replacement_at(
        "src/b.py",
        digest(&original_b).to_vec(),
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 1,
            replacement: b"b".to_vec(),
        }],
    );
    let bytes = Harness::result_full(
        vec![
            Harness::diagnostic("unused", true),
            Harness::diagnostic_with(
                i32::from(proto::Severity::Warning),
                "lint-tool",
                "src/b.py",
                "unused",
                true,
            ),
        ],
        vec![],
        vec![change_a, change_b],
        vec![
            FileSnapshot {
                path: "src/a.py".to_owned(),
                digest: digest(&original_a).to_vec(),
            },
            FileSnapshot {
                path: "src/b.py".to_owned(),
                digest: digest(&original_b).to_vec(),
            },
        ],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    harness.write_source("src/b.py", "z = 2\n");
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 1i32);
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/b.py")).expect("source"),
        b"z = 2\n"
    );
    assert_eq!(
        change_effects(&out),
        [
            applied_change("src/a.py"),
            refused_change("src/b.py", "stale_source")
        ]
    );
}

fn replacement_only(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement(b"y")]),
    ));
    harness
}

#[test]
fn stale_source_without_diagnostics_fails_every_quality_command() {
    for command in ["lint", "format", "typecheck"] {
        let harness_3 = replacement_only(&format!("refused-json-{command}"));
        harness_3.write_source("src/a.py", "z = 2\n");
        let (code_4, out_4, err_4) = harness_3.run(&[command, "--apply", "--output=json"]);
        assert_eq!(code_4, 1i32, "{command}: {out_4}{err_4}");
        assert_eq!(
            fs::read(harness_3.workspace.join("src/a.py")).expect("source"),
            b"z = 2\n",
            "{command}"
        );
        let events = json_events(&out_4);
        let change = event(&events, "change");
        assert_eq!(change["effect"], serde_json::json!("refused"), "{command}");
        assert_eq!(
            change["reason"],
            serde_json::json!("stale_source"),
            "{command}"
        );
        let finished = event(&events, "command_finished");
        assert_eq!(finished["exit_code"], serde_json::json!(1i32), "{command}");
        assert_eq!(
            finished["changes"],
            serde_json::json!({"create": 0i32, "modify": 1i32, "applied": 0i32, "refused": 1i32}),
            "{command}"
        );
    }
}

#[test]
fn mixed_apply_without_diagnostics_fails_and_keeps_the_written_file() {
    let mut harness = Harness::two_file_replacements("mixed-apply-no-diagnostics");
    let changes = vec![
        harness.replacement_in("src/a.py", b"y"),
        harness.replacement_in("src/b.py", b"b"),
    ];
    let original_a = fs::read(harness.workspace.join("src/a.py")).expect("source");
    let original_b = fs::read(harness.workspace.join("src/b.py")).expect("source");
    let bytes = Harness::result_full(
        vec![],
        vec![],
        changes,
        vec![
            FileSnapshot {
                path: "src/a.py".to_owned(),
                digest: digest(&original_a).to_vec(),
            },
            FileSnapshot {
                path: "src/b.py".to_owned(),
                digest: digest(&original_b).to_vec(),
            },
        ],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), bytes));
    harness.write_source("src/b.py", "z = 2\n");
    let (code, out, err) = harness.run(&["format", "--apply", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        fs::read(harness.workspace.join("src/a.py")).expect("source"),
        b"y = 1\n"
    );
    assert_eq!(
        fs::read(harness.workspace.join("src/b.py")).expect("source"),
        b"z = 2\n"
    );
    assert_eq!(
        change_effects(&out),
        [
            applied_change("src/a.py"),
            refused_change("src/b.py", "stale_source")
        ]
    );
}

#[test]
fn clean_and_fully_applied_runs_still_succeed() {
    let mut clean = Harness::new("refused-control-clean");
    clean.write_source("src/a.py", "x = 1\n");
    drop(clean.results.insert(
        "//test:corpus".to_owned(),
        clean.valid_result(vec![], vec![]),
    ));
    let (code, out, err) = clean.run(&["format", "--apply", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");

    let applied = replacement_only("refused-control-applied");
    let (code_3, out_3, err_3) = applied.run(&["format", "--apply", "--output=json"]);
    assert_eq!(code_3, 0i32, "{out_3}{err_3}");
    let events = json_events(&out_3);
    assert_eq!(
        event(&events, "command_finished")["changes"],
        serde_json::json!({"create": 0i32, "modify": 1i32, "applied": 1i32, "refused": 0i32})
    );
}

#[test]
fn refusal_fails_even_when_findings_stay_below_the_threshold() {
    let mut harness = Harness::new("refused-below-threshold");
    harness.write_source("src/a.py", "x = 1\n");
    let info = Harness::diagnostic_with(
        i32::from(proto::Severity::Info),
        "lint-tool",
        "src/a.py",
        "note",
        false,
    );
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![info.clone()], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "--apply", "--fail-on=error", "--output=text"]);
    assert_eq!(code, 0i32, "control: {out}{err}");

    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![info], vec![harness.replacement(b"y")]),
    ));
    harness.write_source("src/a.py", "z = 2\n");
    let (code_2, out_2, err_2) =
        harness.run(&["lint", "--apply", "--fail-on=error", "--output=json"]);
    assert_eq!(code_2, 1i32, "{out_2}{err_2}");
    assert_eq!(
        change_effects(&out_2),
        [refused_change("src/a.py", "stale_source")]
    );
}

#[test]
fn typed_quality_request_preserves_severity_to_the_exit_code() {
    for (args, code) in [
        (vec!["lint", "--fail-on=error", "--output=text"], 0i32),
        (vec!["lint", "--fail-on=warning", "--output=text"], 1i32),
    ] {
        let mut harness = Harness::new("typed-severity-");
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![Harness::diagnostic("unused", false)], vec![]),
        ));
        let (got, out, _) = harness.run(&args);
        assert_eq!(got, code, "{args:?}: {out}");
    }
}

fn quality_phase(harness: &Harness, words: &[&str]) -> PhaseRun {
    let parsed = dx_plan::args::parse(&cli::strings(words)).expect("parse");
    let inv = dx_plan::args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("here");
    let request = inv.quality_request().expect("quality request");
    let runner = harness.runner();
    let mut out = Vec::new();
    let mut err = Vec::new();
    dx_exec_quality::execute_quality_phase(&request, harness.env(&runner, &mut out, &mut err), None)
}

#[test]
fn apply_phase_reports_written_effects_in_every_output_mode() {
    for output in ["--output=text", "--output=json", "--diff"] {
        let mut harness = Harness::new("phase-effects-written");
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![harness.replacement(b"y")]),
        ));
        let run = quality_phase(&harness, &["format", "--apply", output]);
        assert_eq!(run.code, 0i32, "{output}");
        assert_eq!(
            run.effects,
            PhaseEffects {
                changes: 1,
                applied: 1,
                not_applied: 0,
            },
            "{output}"
        );
        assert!(run.effects.touched(), "{output}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"y = 1\n",
            "{output}"
        );
    }
}

#[test]
fn clean_apply_phase_touches_nothing() {
    let mut harness = Harness::new("phase-effects-clean");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let run = quality_phase(&harness, &["format", "--apply", "--output=text"]);
    assert_eq!(run.code, 0i32);
    assert_eq!(run.kind, PhaseKind::Clean);
    assert_eq!(run.effects, PhaseEffects::default());
    assert!(!run.effects.touched());
}

#[test]
fn a_bazel_host_failure_ends_the_phase_as_host() {
    let mut disk_full = Harness::new("phase-kind-disk-full");
    disk_full.bazel_code = 36i32;
    disk_full.free_disk_bytes = Some(1 << 20i32);
    let mut local_environment = Harness::new("phase-kind-local-environment");
    local_environment.bazel_code = 36i32;
    let mut crashed = Harness::new("phase-kind-server-crashed");
    crashed.bazel_code = 37i32;
    let mut out_of_memory = Harness::new("phase-kind-out-of-memory");
    out_of_memory.bazel_code = 33i32;
    let mut crashed_unread = Harness::new("phase-kind-crashed-unread");
    crashed_unread.bazel_code = 37i32;
    crashed_unread.skip_bep = true;
    let mut launch_failed = Harness::new("phase-kind-launch-failed");
    launch_failed.io_error = true;
    let mut signalled = Harness::new("phase-kind-signalled");
    signalled.signalled = true;
    for (mut harness, code) in [
        (disk_full, 36i32),
        (local_environment, 36i32),
        (crashed, 37i32),
        (out_of_memory, 33i32),
        (crashed_unread, 37i32),
        (launch_failed, 1i32),
        (signalled, 1i32),
    ] {
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        for phase in ["format", "lint", "typecheck"] {
            let run = quality_phase(&harness, &[phase, "--output=text"]);
            assert_eq!(run.code, code, "{phase}: {:?}", run.kind);
            assert_eq!(run.kind, PhaseKind::Host, "{phase}: exit {code}");
            let (exit, out, _) = harness.run(&[phase, "--output=json"]);
            assert_eq!(exit, code, "{out}");
            let events = json_events(&out);
            let ends: Vec<&serde_json::Value> = events_of_kind(&events, "command_finished")
                .into_iter()
                .map(|event| &event["exit_code"])
                .collect();
            assert_eq!(ends, [&serde_json::json!(code)], "{out}");
            assert_eq!(
                events.last().expect("last")["event"],
                "command_finished",
                "{out}"
            );
        }
    }
}

#[test]
fn a_local_environment_failure_points_at_the_machine_not_the_build() {
    let mut harness = Harness::new("hint-local-environment");
    harness.write_source("src/a.py", "x = 1\n");
    harness.bazel_code = 36i32;
    for phase in ["format", "lint"] {
        let (code, _, err) = harness.run(&[phase, "--output=text"]);
        assert_eq!(code, 36i32, "{err}");
        assert!(err.contains("fix the problem on this machine"), "{err}");
        assert!(!err.contains("fix the Bazel error"), "{err}");
    }
}

#[test]
fn a_bazel_exit_with_partial_results_ends_the_phase_as_tool() {
    let mut harness = Harness::new("phase-kind-tool");
    harness.write_source("src/a.py", "x = 1\n");
    harness.bazel_code = 1i32;
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let run = quality_phase(&harness, &["format", "--output=text"]);
    assert_eq!(run.code, 1i32);
    assert_eq!(run.kind, PhaseKind::Tool);
}

#[test]
fn a_bazel_failure_keeps_bazels_exit_code() {
    let mut harness = Harness::new("phase-bazel-code");
    harness.write_source("src/a.py", "x = 1\n");
    harness.bazel_code = 3i32;
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let run = quality_phase(&harness, &["format", "--output=text"]);
    assert_eq!(run.code, 3i32);
}

#[test]
fn a_compile_only_bazel_exit_ends_the_phase_as_compile() {
    let harness = Harness::new("phase-kind-compile");
    let uri = stderr_file(&harness, "rustc", RENDERED_E0308);
    let action = failed_action("//app:bin", "c1", "Rustc", "out/bin", &uri);
    let harness_2 = Harness {
        bazel_code: 1,
        raw_bep: Some(vec![action]),
        ..harness
    };
    let run = quality_phase(&harness_2, &["lint", "--output=text"]);
    assert_eq!(run.code, 1i32);
    assert_eq!(run.kind, PhaseKind::Compile);
    assert!(!run.effects.touched());
}

#[test]
fn a_refused_change_ends_the_phase_as_findings() {
    let harness = replacement_only("phase-kind-refused");
    harness.write_source("src/a.py", "z = 2\n");
    let run = quality_phase(&harness, &["format", "--apply", "--output=text"]);
    assert_eq!(run.code, 1i32);
    assert_eq!(run.kind, PhaseKind::Findings);
    assert_eq!(
        run.effects,
        PhaseEffects {
            changes: 1,
            applied: 0,
            not_applied: 1,
        }
    );
}

#[test]
fn a_named_path_that_no_target_checks_is_refused() {
    for command in ["format", "lint", "typecheck", "check"] {
        for (scopes, code, message) in [
            (
                vec!["pkg/notes.cfg"],
                "no_owner",
                "no Bazel target owns pkg/notes.cfg: add the files to a target srcs list or pass explicit target labels (queried as //pkg:notes.cfg)",
            ),
            (
                vec!["pkg/src/lib.rs", "pkg/notes.cfg"],
                "no_owner",
                "no Bazel target owns pkg/notes.cfg: add the files to a target srcs list or pass explicit target labels (queried as //pkg:notes.cfg)",
            ),
            (
                vec!["plain"],
                "invalid_scope",
                "no targets found for \"//plain/...\": Bazel finds no package under that path",
            ),
        ] {
            let harness = Harness::umbrella_clean("unchecked-path");
            harness.write_source("pkg/BUILD.bazel", "");
            harness.write_source("pkg/src/lib.rs", "pub fn a() {}\n");
            harness.write_source("pkg/notes.cfg", "x\n");
            harness.write_source("plain/notes.cfg", "x\n");
            if code == "invalid_scope" {
                drop(harness.query.standing_sources.take());
                harness
                    .query
                    .script_failure(3, "ERROR: no targets found beneath 'plain'\n");
            }
            for _query in ["the file's package", "the workspace"] {
                harness
                    .query
                    .script_graph(&[graph_rule("//pkg:lib", &["//pkg:src/lib.rs"], &[])]);
            }
            let args: Vec<&str> = [command, "--output=json"]
                .into_iter()
                .chain(scopes.iter().copied())
                .collect();
            let (exit, out, err) = harness.run(&args);
            let events = json_events(&out);
            let errors: Vec<(String, String)> = events_of_kind(&events, "error")
                .into_iter()
                .map(|event| {
                    let text = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
                    (text("code"), text("message"))
                })
                .collect();
            assert_eq!(
                (exit, errors),
                (2i32, vec![(code.to_owned(), message.to_owned())]),
                "{command} {scopes:?}: {out}{err}"
            );
        }
    }
}

#[test]
fn lint_names_a_file_that_no_target_checks_and_keeps_its_exit_code() {
    let harness = Harness::umbrella_clean("lint-unplaced");
    harness.write_source(
        "BUILD.bazel",
        "load(\"@rules_dx//core:defs.bzl\", \"yaml_library\")\n",
    );
    harness.write_source("a.yaml", "a: 1\n");
    harness
        .query
        .stand_checked(&["//:BUILD.bazel", "//src:a.py"]);
    let (code, out, err) = harness.run(&["lint", "//...", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        stderr_diagnostics(&err),
        [("files_unchecked", "no target checks a.yaml")],
        "{err}"
    );
}
