#[cfg(unix)]
use super::test_support::invocation;
use super::test_support::{
    Harness, RENDERED_E0308, cut_off_bep, event, event_kinds, events_of_kind, failed_action,
    graph_rule, intended_witness, json_events, stderr_file,
};
use dx_digest::blake3 as digest;
use dx_exec_core::common::PhaseEffects;
use dx_exec_core::common::PhaseKind;
use dx_exec_core::common::PhaseRun;
use dx_plan::resolve::rule_graph::QUERY_FLAGS;
use dx_testing::cli;
use quality_result::proto;
use quality_result::proto::FileSnapshot;
#[cfg(unix)]
use std::ffi::OsString;
use std::fs;

fn error_codes(out: &str) -> Vec<String> {
    events_of_kind(&json_events(out), "error")
        .into_iter()
        .filter_map(|error| error["code"].as_str().map(str::to_owned))
        .collect()
}

fn change_effects(out: &str) -> Vec<(String, String, String)> {
    events_of_kind(&json_events(out), "change")
        .into_iter()
        .map(|change| {
            let field = |key: &str| change[key].as_str().unwrap_or_default().to_owned();
            (field("path"), field("effect"), field("reason"))
        })
        .collect()
}

fn applied(path: &str) -> (String, String, String) {
    (path.to_owned(), "applied".to_owned(), String::new())
}

fn refused(path: &str, reason: &str) -> (String, String, String) {
    (path.to_owned(), "refused".to_owned(), reason.to_owned())
}

#[test]
fn check_mode_clean_run_succeeds() {
    let mut harness = Harness::new("check-clean");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "//...", "--output=text"]);
    assert_eq!(code, 0i32);
    assert!(out.contains("Running lint analysis for"));
    assert!(err.contains("no findings in 1 target(s)"), "{err}");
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
    assert_eq!(code, 1i32);
    assert!(out.contains("Running lint analysis for //..."));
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
        assert_eq!(default_code, 1i32, "{command}");
        assert!(!default_out.contains("Applied"), "{command}");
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
        if command == "lint" {
            assert!(default_out.contains("Running lint analysis for //..."));
            assert!(
                default_out.contains("src/a.py:1:1: warning: unused [lint-tool/rule] (fixable)")
            );
        }
    }
}

#[test]
fn apply_mode_applies_once_and_hides_fixed_findings() {
    for command in ["lint", "typecheck", "format"] {
        let harness = Harness::umbrella_findings(&format!("apply-once-{command}"));
        let (code, out, _) = harness.run(&[command, "--apply", "--output=text"]);
        assert_eq!(code, 0i32, "{command} apply must succeed");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"y = 1\n",
            "{command} must apply the candidate"
        );
        assert!(out.contains("Applied 1 file(s)."), "{command} {out}");
        assert!(!out.contains("unused"), "{command} {out}");
        assert_eq!(
            harness.seen_env.borrow().len(),
            1,
            "{command} apply must launch Bazel exactly once, no post-apply rerun"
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
    assert!(out.contains("--- a/src/a.py"));
    assert!(out.contains("+++ b/src/a.py"));
    assert!(!out.contains("Running lint"));
}

#[test]
fn diff_mode_with_unsafe_prints_patch_and_writes_nothing() {
    for flags in [&["lint", "--diff"][..], &["lint", "--diff", "--unsafe"][..]] {
        let harness = Harness::umbrella_findings("diff-unsafe");
        let (code, out, _) = harness.run(flags);
        assert_eq!(code, 1i32, "{flags:?}");
        assert!(out.contains("--- a/src/a.py"), "{flags:?}: {out}");
        assert!(out.contains("+++ b/src/a.py"), "{flags:?}: {out}");
        assert!(!out.contains("Applied"), "{flags:?}: {out}");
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
    assert_eq!(code, 1i32);
    assert!(out.contains("Wrote sarif report to out.sarif."));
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
    assert_eq!(code, 2i32);
    assert!(err.contains("usage"));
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
    assert_eq!(code, 0i32);
    assert!(
        out.contains("Running lint analysis for //pkg:extra //pkg:lib"),
        "{out}"
    );
    let calls = harness.query.calls.borrow();
    let graphs = calls
        .iter()
        .filter(|argv| {
            argv.windows(QUERY_FLAGS.len())
                .any(|flags| flags.iter().eq(QUERY_FLAGS.iter()))
        })
        .count();
    assert_eq!(graphs, 1, "one rule graph query: {calls:?}");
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
fn workspace_clippy_config_without_an_owner_succeeds_with_the_notice() {
    let harness = Harness::new("workspace-clippy-config-scope");
    harness.write_source(
        ".bazelrc",
        "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
    );
    harness.write_source("tools/workspace/BUILD.bazel", "");
    harness.write_source("tools/workspace/clippy.toml", "");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/src/lib.rs", "pub fn a() {}\n");
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:src/lib.rs"], &[])]);
    harness
        .query
        .stand_sources(0, &["//tools/workspace:clippy.toml"]);
    let (code, out, err) = harness.run(&["lint", "tools/workspace/clippy.toml", "--output=text"]);
    assert!(
        !out.contains("Running lint analysis for //..."),
        "an explicit config file no longer stands for the workspace: {out}"
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!out.contains("pkg/src/lib.rs"), "{out}{err}");
    assert!(
        err.contains(
            "next: checked only the owners of tools/workspace/clippy.toml; run `dx check`"
        ),
        "{code} {out}{err}"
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
    assert!(
        !out.contains("Running lint analysis for //..."),
        "{out}{err}"
    );
    assert!(
        err.contains("next: checked only the owners of"),
        "{out}{err}"
    );
}

#[test]
fn quiet_hides_the_bound_config_notice() {
    let harness = bound_clippy_harness("bound-clippy-quiet");
    let (code, out, err) = harness.run(&["lint", "tools/workspace/clippy.toml", "--quiet"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("next: checked only"), "{out}{err}");
}

#[test]
fn directory_scope_plans_pattern_without_an_owner_query() {
    let harness = Harness::new("dir-scope");
    harness.write_source("src/a.py", "x = 1\n");
    harness.query.stand_sources(0, &["//src:a.py"]);
    let (code, out, _) = harness.run(&["lint", "src"]);
    assert_eq!(code, 0i32);
    assert!(out.contains("Running lint analysis for //src/..."), "{out}");
    let expressions = harness.query.expressions.borrow();
    assert!(
        expressions
            .iter()
            .all(|expression| expression.starts_with("set(") && expression.contains("//src/...")),
        "only the scoped sources: {expressions:?}"
    );
}

#[test]
fn here_flag_selects_cwd_tree_without_an_owner_query() {
    let mut harness = Harness::new("here-scope");
    harness.write_source("src/a.py", "x = 1\n");
    harness.query.stand_sources(0, &["//src:a.py"]);
    harness.cwd = harness.workspace.join("src");
    let (code, out, _) = harness.run(&["lint", "--here"]);
    assert_eq!(code, 0i32);
    assert!(out.contains("Running lint analysis for //src/..."), "{out}");
    let expressions = harness.query.expressions.borrow();
    assert!(
        expressions
            .iter()
            .all(|expression| expression.starts_with("set(") && expression.contains("//src/...")),
        "only the scoped sources: {expressions:?}"
    );

    let root = Harness::new("here-root");
    root.write_source("src/a.py", "x = 1\n");
    let (code_5, out_5, _) = root.run(&["lint", "--here"]);
    assert_eq!(code_5, 0i32);
    assert!(out_5.contains("Running lint analysis for //..."), "{out_5}");
}

#[test]
fn missing_path_scope_fails_pre_execution() {
    let harness = Harness::new("missing-scope");
    let (code, _, err) = harness.run(&["lint", "nope.py"]);
    assert_eq!(code, 2i32);
    assert!(err.contains("nope.py"), "{err}");
    assert!(harness.query.calls.borrow().is_empty());
}

#[test]
fn external_scope_fails_pre_execution() {
    let harness = Harness::new("external-scope");
    let (code, _, err) = harness.run(&["lint", "@repo//pkg/..."]);
    assert_eq!(code, 2i32);
    assert!(err.contains("@repo//pkg/..."), "{err}");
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
        [refused("src/a.py", "incomplete_collection")]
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
        [refused("src/a.py", "incomplete_collection")]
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
    let (code, out, err) = harness.run(&["lint", "--apply", "--diff"]);
    assert_eq!(code, 1i32);
    assert!(out.contains("--- a/src/a.py"));
    assert!(err.contains("Not applied: src/a.py (incomplete_collection)"));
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
    assert_eq!(change_effects(&out), [refused("src/a.py", "stale_source")]);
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
        [applied("src/a.py"), refused("src/b.py", "stale_source")]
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
        let harness = replacement_only(&format!("refused-text-{command}"));
        harness.write_source("src/a.py", "z = 2\n");
        let (code, out, err) = harness.run(&[command, "--apply", "--output=text"]);
        assert_eq!(code, 1i32, "{command}: {out}{err}");
        assert_eq!(
            fs::read(harness.workspace.join("src/a.py")).expect("source"),
            b"z = 2\n",
            "{command}"
        );
        assert!(
            err.contains("Not applied: src/a.py (stale_source)"),
            "{command}: {err}"
        );
        assert!(err.contains("next: "), "{command}: {err}");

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
        [applied("src/a.py"), refused("src/b.py", "stale_source")]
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
        [refused("src/a.py", "stale_source")]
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

#[test]
fn typed_quality_request_preserves_passthrough_and_default_scope() {
    let mut harness = Harness::new("typed-passthrough-");
    harness.write_source("src/a.py", "x = 1\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "--output=text", "--", "--jobs=4"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("Running lint analysis for //..."), "{out}");
    assert!(err.contains("no findings in 1 target(s)"), "{err}");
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
    let mut crashed = Harness::new("phase-kind-server-crashed");
    crashed.bazel_code = 37i32;
    let mut out_of_memory = Harness::new("phase-kind-out-of-memory");
    out_of_memory.bazel_code = 33i32;
    let mut launch_failed = Harness::new("phase-kind-launch-failed");
    launch_failed.io_error = true;
    let mut signalled = Harness::new("phase-kind-signalled");
    signalled.signalled = true;
    for (mut harness, code) in [
        (disk_full, 36i32),
        (crashed, 37i32),
        (out_of_memory, 33i32),
        (launch_failed, 1i32),
        (signalled, 1i32),
    ] {
        harness.write_source("src/a.py", "x = 1\n");
        drop(harness.results.insert(
            "//test:corpus".to_owned(),
            harness.valid_result(vec![], vec![]),
        ));
        let run = quality_phase(&harness, &["format", "--output=text"]);
        assert_eq!(run.code, code, "{:?}", run.kind);
        assert_eq!(run.kind, PhaseKind::Host, "exit {code}");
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
fn a_file_without_a_target_runs_nothing_and_succeeds() {
    for command in ["format", "lint", "typecheck"] {
        let harness = Harness::new(&format!("unowned-{command}"));
        harness.write_source("pkg/BUILD.bazel", "");
        harness.write_source("pkg/src/lib.rs", "pub fn a() {}\n");
        harness.write_source("pkg/notes.cfg", "x\n");
        harness
            .query
            .script_graph(&[graph_rule("//pkg:lib", &["//pkg:src/lib.rs"], &[])]);
        let (code, out, err) = harness.run(&[command, "pkg/notes.cfg", "--output=text"]);
        assert_eq!(code, 0i32, "{command}: {out}{err}");
        assert!(out.contains("no affected targets"), "{command}: {out}{err}");
    }
}

#[test]
fn unowned_file_beside_an_owned_one_checks_only_the_owned_one() {
    let mut harness = Harness::new("unowned-beside-owned");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/src/lib.rs", "pub fn a() {}\n");
    harness.write_source("pkg/notes.cfg", "x\n");
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:src/lib.rs"], &[])]);
    harness.query.stand_sources(0, &["//pkg:src/lib.rs"]);
    drop(
        harness
            .results
            .insert("//pkg:lib".to_owned(), harness.valid_result(vec![], vec![])),
    );
    let (code, out, err) =
        harness.run(&["lint", "pkg/src/lib.rs", "pkg/notes.cfg", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!out.contains("no affected targets"), "{out}{err}");
}
