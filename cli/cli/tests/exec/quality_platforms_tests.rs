use super::test_support::*;
use dx_digest::blake3 as digest;
use dx_process::{ChildStatus, PinnedVar, Runner};
use quality_result::proto;
use quality_result::proto::FileSnapshot;
use serde_json::Value;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::Path;

const HOSTS: [&str; 2] = ["windows_x86_64", "linux_arm64"];

struct ByHost {
    runners: Vec<(&'static str, FakeRunner)>,
}

impl ByHost {
    fn first(&self) -> &FakeRunner {
        &self.runners.first().expect("a host").1
    }

    fn for_argv(&self, argv: &[String]) -> &FakeRunner {
        let options = platform_options(argv);
        let entry = self
            .runners
            .iter()
            .find(|entry| options.iter().any(|option| option.ends_with(entry.0)))
            .expect("a platform option for a known host");
        &entry.1
    }
}

impl Runner for ByHost {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.first().free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> PinnedVar {
        self.first().pinned_tool(var)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.for_argv(argv).run(argv, cwd, env)
    }

    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<ChildStatus>> {
        self.for_argv(argv).run_app(argv, cwd, env, withdraw, held)
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.for_argv(argv).run_hermetic(argv, cwd, env)
    }

    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        self.for_argv(argv).run_watched(argv, cwd, env, watch)
    }

    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        self.for_argv(argv)
            .run_withdrawable(argv, cwd, env, withdraw)
    }

    fn tool_version(&self, path: &Path) -> Option<String> {
        self.first().tool_version(path)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.first().vars()
    }
}

pub(super) fn platform_options(argv: &[String]) -> Vec<&str> {
    argv.iter()
        .filter_map(|arg| arg.strip_prefix("--platforms="))
        .collect()
}

fn lint_for_hosts(name: &str, tool: &str, path: &str, message: &str) -> (Harness, i32, String) {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    harness.write_source(path, "x\n");
    let result = Harness::result_full(
        vec![Harness::diagnostic_with(
            i32::from(proto::Severity::Warning),
            tool,
            path,
            message,
            false,
        )],
        vec![],
        vec![],
        vec![FileSnapshot {
            path: path.to_owned(),
            digest: digest(b"x\n").to_vec(),
        }],
    );
    drop(harness.results.insert("//test:corpus".to_owned(), result));
    let (code, out, err) = harness.run(&[
        "lint",
        "--hosts=windows_x86_64,linux_arm64",
        "--output=json",
    ]);
    assert_eq!(err, "", "{out}");
    (harness, code, out)
}

#[test]
fn lint_platforms_builds_once_per_host_and_reports_each_language_once() {
    for (lang, tool, path, message) in [
        ("rust", "clippy", "src/lib.rs", "needless borrow"),
        ("go", "govet", "cmd/main.go", "printf format mismatch"),
        ("cc", "clang-tidy", "src/main.cc", "use nullptr"),
    ] {
        let (harness, code, text) =
            lint_for_hosts(&format!("platforms-{lang}"), tool, path, message);
        assert_eq!(code, 1i32, "{lang}: {text}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), HOSTS.len(), "{lang}: {builds:?}");
        for (argv, host) in builds.iter().zip(HOSTS) {
            let options = platform_options(argv);
            assert_eq!(options.len(), 1, "{lang}: {argv:?}");
            assert!(
                options[0].ends_with(&format!("//tools/platforms:{host}")),
                "{lang}: {options:?}"
            );
        }
        let events = json_events(&text);
        let reported: Vec<&Value> = events_of_kind(&events, "diagnostic")
            .into_iter()
            .filter(|event| event["message"] == message)
            .collect();
        assert_eq!(reported.len(), 1, "{lang}: {text}");
        assert_eq!(reported[0]["tool"], tool, "{lang}: {text}");
    }
}

#[test]
fn lint_for_a_web_platform_builds_for_that_platform() {
    let mut harness = Harness::new("platforms-web");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, out, err) = harness.run(&["lint", "--hosts=web_wasm32", "--output=json"]);
    assert_eq!(code, 0i32, "{out} {err}");
    let builds = harness.build_argv.borrow();
    assert_eq!(builds.len(), 1, "{builds:?}");
    let options = platform_options(&builds[0]);
    assert_eq!(options.len(), 1, "{builds:?}");
    assert!(
        options[0].ends_with("//platforms:web_wasm32"),
        "{options:?}"
    );
}

#[test]
fn lint_without_platforms_passes_no_platform_option() {
    let mut harness = Harness::new("platforms-absent");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    assert_eq!(harness.run(&["lint", "--output=json"]).0, 0i32);
    let builds = harness.build_argv.borrow();
    assert_eq!(builds.len(), 1, "{builds:?}");
    assert!(platform_options(&builds[0]).is_empty(), "{builds:?}");
}

fn warning(tool: &str, path: &str, message: &str) -> proto::Diagnostic {
    Harness::diagnostic_with(
        i32::from(proto::Severity::Warning),
        tool,
        path,
        message,
        false,
    )
}

fn snapshot(path: &str) -> FileSnapshot {
    FileSnapshot {
        path: path.to_owned(),
        digest: digest(b"x\n").to_vec(),
    }
}

fn lint_with_hosts(
    name: &str,
    per_host: &[(&'static str, &str, Vec<proto::Diagnostic>)],
) -> (i32, Vec<Value>) {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    harness.write_source("src/lib.rs", "x\n");
    let mut runners = Vec::new();
    for entry in per_host {
        let (host, label, diagnostics) = (entry.0, entry.1, &entry.2);
        let result = Harness::result_full(
            diagnostics.clone(),
            vec![],
            vec![],
            vec![snapshot("src/lib.rs")],
        );
        harness.results.clear();
        drop(harness.results.insert(label.to_owned(), result));
        runners.push((host, harness.runner()));
    }
    let runner = ByHost { runners };
    let inv = harness
        .parse_words(
            &[
                "lint",
                "--hosts=windows_x86_64,linux_arm64",
                "--output=json",
            ],
            false,
        )
        .expect("parse");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = harness.run_streams(&inv, &runner, &mut out, &mut err);
    (code, json_events(&String::from_utf8(out).expect("stdout")))
}

fn events<'events>(all: &'events [Value], kind: &str) -> Vec<&'events Value> {
    all.iter().filter(|event| event["event"] == kind).collect()
}

#[test]
fn findings_that_differ_per_host_are_merged_and_counted_once() {
    let shared = warning("clippy", "src/lib.rs", "needless borrow");
    let (code, all) = lint_with_hosts(
        "platforms-differ",
        &[
            (
                "windows_x86_64",
                "//test:win",
                vec![
                    shared.clone(),
                    warning("clippy", "src/lib.rs", "windows only"),
                ],
            ),
            (
                "linux_arm64",
                "//test:lin",
                vec![shared, warning("clippy", "src/lib.rs", "arm only")],
            ),
        ],
    );
    assert_eq!(code, 1i32);
    let found = events(&all, "diagnostic");
    assert_eq!(found.len(), 3, "{found:?}");
    let twice = found
        .iter()
        .find(|event| event["message"] == "needless borrow")
        .expect("the shared finding");
    assert_eq!(twice["count"], 1u64, "{twice}");
    let targets: Vec<&str> = twice["origins"]
        .as_array()
        .expect("origins")
        .iter()
        .filter_map(|origin| origin["target"].as_str())
        .collect();
    assert_eq!(targets, vec!["//test:lin", "//test:win"], "{twice}");
    for message in ["windows only", "arm only"] {
        let single = found
            .iter()
            .find(|event| event["message"] == message)
            .expect("a host-specific finding");
        assert_eq!(single["origins"].as_array().expect("origins").len(), 1);
    }
    let finished = events(&all, "command_finished");
    assert_eq!(finished[0]["diagnostics"]["warning"], 3u64, "{finished:?}");
    assert_eq!(finished[0]["findings"]["by_tool"]["clippy"], 3u64);
}

#[test]
fn a_finding_without_a_path_is_reported_once_across_hosts() {
    let mut loose = warning("clippy", "", "workspace-wide note");
    loose.start_byte = None;
    loose.end_byte = None;
    let (_, all) = lint_with_hosts(
        "platforms-pathless",
        &[
            ("windows_x86_64", "//test:win", vec![loose.clone()]),
            ("linux_arm64", "//test:lin", vec![loose]),
        ],
    );
    let found = events(&all, "diagnostic");
    assert_eq!(found.len(), 1, "{found:?}");
    let finished = events(&all, "command_finished");
    assert_eq!(finished[0]["diagnostics"]["warning"], 1u64, "{finished:?}");
}

#[test]
fn a_clean_run_counts_each_target_once_across_hosts() {
    let mut harness = Harness::new("platforms-clean");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    ));
    let (code, _, err) = harness.run(&["lint", "--hosts=windows_x86_64,linux_arm64"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(err.contains("no findings in 1 target(s)"), "{err}");
}

fn failing_hosts(name: &str, codes: Vec<i32>) -> (i32, Vec<Value>) {
    let harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let uri = stderr_file(&harness, "e1", "error: boom\n");
    let line = failed_action("//app:bin", "c1", "Rustc", "bazel-out/bin/app/bin", &uri);
    let failing = Harness {
        raw_bep: Some(vec![line]),
        launch_codes: codes,
        ..harness
    };
    let (code, out, _) = failing.run(&[
        "lint",
        "--hosts=windows_x86_64,linux_arm64",
        "--output=json",
    ]);
    (code, json_events(&out))
}

#[test]
fn lint_platforms_fails_when_one_host_build_fails() {
    let (code, all) = failing_hosts("platforms-one-fails", vec![0i32, 1i32]);
    assert_eq!(code, 1i32);
    let exits = events(&all, "error");
    assert_eq!(exits.len(), 1, "{exits:?}");
    assert!(
        exits[0]["detail"]
            .as_str()
            .or_else(|| exits[0]["message"].as_str())
            .is_some_and(|text| text.contains("for linux_arm64")),
        "{exits:?}"
    );
}

#[test]
fn a_server_crash_on_a_later_host_decides_the_exit_code() {
    for codes in [vec![1i32, 37i32], vec![37i32, 1i32]] {
        let (code, all) = failing_hosts("platforms-crash", codes.clone());
        assert_eq!(code, 37i32, "{codes:?}");
        assert_eq!(events(&all, "error").len(), 2, "{codes:?}: {all:?}");
    }
}

#[test]
fn a_build_failure_every_host_hits_is_reported_once() {
    let (code, all) = failing_hosts("platforms-same-failure", vec![1i32]);
    assert_eq!(code, 1i32);
    assert_eq!(events(&all, "build_failure").len(), 1, "{all:?}");
    assert_eq!(events(&all, "error").len(), 2, "{all:?}");
}
