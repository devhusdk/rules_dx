use super::test_support::*;
use core::cell::RefCell;
use dx_exec_core::common::{PhaseKind, PhaseRun};
use dx_exec_quality::check_build::UmbrellaChecks;
use dx_exec_quality::execute_quality_phase;
use dx_plan::args;
use dx_plan::args::{Command, Invocation};
use dx_plan::plan;
use dx_plan::resolve::RepositoryOptionsQuery;
use dx_process::{ChildStatus, Runner};
use dx_testing::cli;
use serde_json::Value;
use std::fs;
use std::io;
use std::path::Path;

type Events = Vec<(Option<&'static str>, String)>;

type BothWays = ([Vec<(PhaseRun, String, String)>; 2], [Vec<Vec<String>>; 2]);

struct KilledSharedBuild<R> {
    inner: R,
    writes_events: bool,
}

impl<R: Runner> Runner for KilledSharedBuild<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let shared = argv.iter().any(|arg| arg.starts_with("--aspects="));
        if shared && !self.writes_events {
            return Ok(ChildStatus::signalled(None));
        }
        let status = self.inner.run(argv, cwd, env)?;
        if shared {
            return Ok(ChildStatus::signalled(None));
        }
        Ok(status)
    }
}

fn mixed(name: &str, lint_succeeds: bool) -> (Harness, Events) {
    let harness = Harness::umbrella_clean(name);
    let mut events = aspect_events(&harness, FORMAT_ASPECT, "format finding", true);
    events.extend(aspect_events(
        &harness,
        LINT_ASPECT,
        "lint finding",
        lint_succeeds,
    ));
    events.extend(aspect_events(&harness, TYPECHECK_ASPECT, "", true));
    (harness, events)
}

fn umbrella_invocation(harness: &Harness, words: &[&str]) -> Invocation {
    let parsed = args::parse_with_ci(&cli::strings(words), &|_| None, false).expect("parse");
    args::apply_here(&parsed, &harness.workspace, &harness.cwd).expect("workspace")
}

fn both_ways(setup: impl Fn() -> (Harness, Events), words: &[&str]) -> BothWays {
    let mut runs = [Vec::new(), Vec::new()];
    let mut builds = [Vec::new(), Vec::new()];
    for (way, shares) in [false, true].into_iter().enumerate() {
        let (harness, events) = setup();
        let inv = umbrella_invocation(&harness, words);
        let request = inv.umbrella_request().expect("umbrella request");
        let mut shared = shares.then(|| UmbrellaChecks::new(&request));
        let runner = AspectRunner {
            inner: harness.runner(),
            events,
            builds: RefCell::new(Vec::new()),
        };
        for phase in [Command::Format, Command::Lint, Command::Typecheck] {
            let phase_request = request
                .phase_quality_request(phase, Vec::new())
                .expect("phase request");
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let run = execute_quality_phase(
                &phase_request,
                harness.env(&runner, &mut out, &mut err),
                shared.as_mut(),
            );
            runs[way].push((
                run,
                String::from_utf8(out).expect("stdout"),
                String::from_utf8(err).expect("stderr"),
            ));
        }
        drop(shared);
        builds[way] = runner.builds.take();
        assert!(
            leftover_events(&harness).is_empty(),
            "no bep event files are left behind"
        );
    }
    (runs, builds)
}

fn leftover_events(harness: &Harness) -> Vec<String> {
    fs::read_dir(&harness.temp)
        .expect("temp")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("dx-bep-") && !name.contains(".json.shards"))
        .collect()
}

#[test]
fn shared_phases_report_what_their_own_builds_report() {
    let (runs, builds) = both_ways(
        || mixed("shared-same-output", true),
        &["check", "//test:corpus", "--output=json"],
    );
    assert_eq!(builds[0].len(), 3, "one build per phase on its own");
    assert_eq!(builds[1].len(), 1, "one shared build");
    assert_eq!(runs[1], runs[0]);
    let kinds: Vec<PhaseKind> = runs[1]
        .iter()
        .map(|entry| {
            let run = &entry.0;
            run.kind
        })
        .collect();
    assert_eq!(
        kinds,
        [PhaseKind::Findings, PhaseKind::Findings, PhaseKind::Clean]
    );
    let messages = |out: &str| -> Vec<String> {
        json_events(out)
            .iter()
            .filter(|event| event["event"] == "diagnostic" || event["event"] == "notice")
            .map(|event| event["message"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let format = messages(&runs[1][0].1);
    assert!(
        format.iter().any(|message| message == "format finding"),
        "{format:?}"
    );
    assert!(
        format
            .iter()
            .any(|message| message.starts_with("format-tool")),
        "{format:?}"
    );
    assert!(
        !format.iter().any(|message| message.contains("lint")),
        "{format:?}"
    );
}

#[test]
fn a_lint_failure_in_the_shared_build_leaves_format_and_typecheck_clean() {
    let (runs, builds) = both_ways(
        || mixed("shared-lint-fails", false),
        &["check", "//test:corpus", "--output=json"],
    );
    assert_eq!(builds[1].len(), 1);
    assert_eq!(runs[1], runs[0]);
    let codes: Vec<(i32, PhaseKind)> = runs[1]
        .iter()
        .map(|entry| {
            let run = &entry.0;
            (run.code, run.kind)
        })
        .collect();
    assert_eq!(
        codes,
        [
            (1i32, PhaseKind::Findings),
            (1i32, PhaseKind::Tool),
            (0i32, PhaseKind::Clean)
        ]
    );
    assert!(
        !runs[1][0].1.contains("the tool failed"),
        "format reports no lint failure: {}",
        runs[1][0].1
    );
}

#[test]
fn check_runs_generate_and_one_quality_build_with_every_command_aspect() {
    let harness = Harness::umbrella_clean("shared-two-builds");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let aspects_of = |argv: &[String]| -> Vec<String> {
        argv.iter()
            .find_map(|arg| arg.strip_prefix("--aspects="))
            .expect("aspects")
            .split(',')
            .map(|passed| dx_bep::aspect_key(passed).to_owned())
            .collect()
    };
    let builds = harness.build_argv.borrow();
    assert_eq!(builds.len(), 2, "{builds:?}");
    let passed = aspects_of(&builds[1]);
    for command in [Command::Format, Command::Lint, Command::Typecheck] {
        for aspect in plan::bundles(&[command], None).aspects {
            assert!(
                passed.iter().any(|name| name == aspect),
                "{aspect} missing from {passed:?}"
            );
        }
    }
    let sets = builds[1]
        .iter()
        .filter(|arg| arg.starts_with("--repo_env=DX_QUALITY_SET="))
        .count();
    assert_eq!(sets, 1, "{builds:?}");
    let phases = json_events(&out)
        .into_iter()
        .filter(|event| event["event"] == "phase_finished")
        .count();
    assert_eq!(phases, 4, "{out}");
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

#[test]
fn check_and_lint_leave_inert_pattern_targets_out_of_the_quality_build() {
    let records = [
        ("//pkg:srcs", "filegroup", "filegroup"),
        (
            "//pkg:host_build_test",
            "build_test",
            "@@bazel_skylib+//rules:build_test.bzl%build_test",
        ),
        (
            "//pkg:lib",
            "rust_library",
            "@@rules_rs++rules_rust+rules_rust//rust/private:rust.bzl%rust_library",
        ),
    ]
    .map(|(name, class, key)| {
        serde_json::json!({
            "type": "RULE",
            "rule": {"name": name, "ruleClass": class, "ruleClassKey": key},
        })
        .to_string()
    })
    .join("\n");
    for verb in ["check", "lint"] {
        let harness = Harness::umbrella_clean(&format!("inert-{verb}"));
        harness.write_source("pkg/BUILD.bazel", "");
        *harness.query.standing_sources.borrow_mut() = None;
        harness.query.script_stdout(&records);
        let (code, out, err) = harness.run(&[verb, "//pkg/...", "--output=json"]);
        assert_eq!(code, 0i32, "{verb}: {out}{err}");
        let builds = harness.build_argv.borrow();
        let quality = builds
            .iter()
            .find(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
            .expect("quality build");
        let scope = quality
            .iter()
            .position(|arg| arg == "//pkg/...")
            .expect("scope");
        assert_eq!(
            quality[scope + 1..scope + 3],
            [
                "-//pkg:host_build_test".to_owned(),
                "-//pkg:srcs".to_owned()
            ],
            "{verb}: {quality:?}"
        );
        assert!(
            !quality.iter().any(|arg| arg == "-//pkg:lib"),
            "{verb}: {quality:?}"
        );
    }
}

fn quality_set(argv: &[String]) -> Option<&str> {
    argv.iter()
        .rev()
        .find_map(|arg| arg.strip_prefix("--repo_env=DX_QUALITY_SET="))
}

#[test]
fn a_check_rerun_carries_the_last_quality_set_on_every_bazel_command() {
    let harness = Harness::umbrella_clean("rerun-quality-set");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let last = harness
        .build_argv
        .borrow()
        .iter()
        .find(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
        .and_then(|argv| quality_set(argv).map(str::to_owned))
        .expect("shared build set");
    harness.write_source("src/a.py", "x = 2\n");
    harness.build_argv.borrow_mut().clear();
    harness.query.calls.borrow_mut().clear();
    let mut invocation =
        umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    dx_exec_quality::quality_set::carry_remembered(&mut invocation, &harness.workspace);
    let query = RepositoryOptionsQuery::new(&harness.query, invocation.raw_bazel_options());
    let runner = harness.runner();
    let (mut rerun_out, mut rerun_err) = (Vec::new(), Vec::new());
    let mut env = harness.env(&runner, &mut rerun_out, &mut rerun_err);
    env.query_runner = &query;
    let rerun = dx_cli::execute(&invocation, env);
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&rerun_out),
        String::from_utf8_lossy(&rerun_err)
    );
    assert_eq!(rerun, 0i32, "{output}");
    let launched = harness.build_argv.borrow();
    let queried = harness.query.calls.borrow();
    assert!(
        launched
            .iter()
            .any(|argv| argv.iter().any(|arg| arg.starts_with("--aspects="))),
        "{output}"
    );
    for argv in launched.iter().chain(queried.iter()) {
        assert_eq!(quality_set(argv), Some(last.as_str()), "{argv:?}");
    }
}

#[test]
fn every_command_carries_the_quality_set_the_last_check_built() {
    let harness = Harness::umbrella_clean("remembered-set-commands");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let (code, out, err) = harness.run(&["check", "//test:corpus", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    let built = quality_set(harness.build_argv.borrow().last().expect("check build"))
        .expect("check build set")
        .to_owned();
    for words in [
        &["check"][..],
        &["lint", "//a:x"][..],
        &["test", "//a:x"][..],
        &["build", "//a:x"][..],
        &["generate"][..],
    ] {
        let mut invocation = umbrella_invocation(&harness, words);
        dx_exec_quality::quality_set::carry_remembered(&mut invocation, &harness.workspace);
        assert_eq!(
            quality_set(invocation.raw_bazel_options()),
            Some(built.as_str()),
            "{words:?}"
        );
    }
}

#[test]
fn a_lint_failure_fails_only_lint_in_the_umbrella() {
    let (harness, events) = mixed("shared-umbrella-lint-fails", false);
    let runner = AspectRunner {
        inner: harness.runner(),
        events,
        builds: RefCell::new(Vec::new()),
    };
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(runner.builds.borrow().len(), 1);
    assert_eq!(harness.build_argv.borrow().len(), 1, "generate only");
    let exits: Vec<(String, Value)> = json_events(&out)
        .into_iter()
        .filter(|event| event["event"] == "phase_finished")
        .map(|event| {
            (
                event["phase"].as_str().unwrap_or_default().to_owned(),
                event["exit_code"].clone(),
            )
        })
        .collect();
    assert_eq!(
        exits,
        [
            ("generate".to_owned(), Value::from(0i32)),
            ("format".to_owned(), Value::from(1i32)),
            ("lint".to_owned(), Value::from(1i32)),
            ("typecheck".to_owned(), Value::from(0i32)),
        ],
        "{out}"
    );
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

#[test]
fn a_shared_build_that_is_stopped_is_still_reported_as_the_build() {
    let mut harness = Harness::umbrella_clean("shared-build-stopped");
    harness.build_metrics = Some(String::from(
        r#"{"id":{"buildMetrics":{}},"buildMetrics":{"targetMetrics":{"targetsConfigured":"82361"},"actionSummary":{"runnerCount":[{"name":"total","count":"9"},{"name":"linux-sandbox","count":"9"}]}},"lastMessage":true}"#,
    ));
    let runner = KilledSharedBuild {
        inner: harness.runner(),
        writes_events: true,
    };
    let inv = umbrella_invocation(&harness, &["check", "//test:corpus", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_ne!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let phases = events.last().expect("last")["phases"]
        .as_array()
        .expect("phases");
    let names: Vec<&Value> = phases.iter().map(|phase| &phase["phase"]).collect();
    assert_eq!(
        names,
        ["generate", "build", "format", "lint", "typecheck"],
        "{out}"
    );
    assert_eq!(phases[1]["configured_targets"], 82_361i32, "{out}");
    assert_eq!(phases[1]["processes"]["total"], 9i32, "{out}");
    assert!(phases[2].get("processes").is_none(), "{out}");
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

fn killed_check(name: &str, scope: &str, writes_events: bool) -> (i32, Vec<Value>, String) {
    let (harness, mut events) = mixed(name, true);
    events.retain(|&(aspect, _)| aspect != Some(TYPECHECK_ASPECT));
    let runner = KilledSharedBuild {
        inner: AspectRunner {
            inner: harness.runner(),
            events,
            builds: RefCell::new(Vec::new()),
        },
        writes_events,
    };
    let inv = umbrella_invocation(&harness, &["check", scope, "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(
        runner.inner.builds.borrow().len(),
        usize::from(writes_events),
        "no quality build starts after the stop: {out}{err}"
    );
    assert_eq!(
        harness.build_argv.borrow().len(),
        1,
        "only generate runs besides the stopped build: {out}{err}"
    );
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
    (code, json_events(&out), out)
}

fn by_phase<'event>(
    events: &'event [Value],
    kind: &str,
    field: &str,
) -> Vec<(&'event str, &'event Value)> {
    events
        .iter()
        .filter(|event| event["event"] == kind)
        .map(|event| (event["phase"].as_str().unwrap_or_default(), &event[field]))
        .collect()
}

#[test]
fn a_stopped_shared_build_reports_the_findings_it_finished() {
    let (code, events, out) = killed_check("stopped-build-findings", "//test:corpus", true);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        by_phase(&events, "diagnostic", "message"),
        [
            ("format", &Value::from("format finding")),
            ("lint", &Value::from("lint finding")),
        ],
        "{out}"
    );
    assert_eq!(
        by_phase(&events, "phase_finished", "exit_code"),
        [
            ("generate", &Value::from(0i32)),
            ("format", &Value::from(1i32)),
            ("lint", &Value::from(1i32)),
            ("typecheck", &Value::from(1i32)),
        ],
        "{out}"
    );
    let stops: Vec<&str> = events
        .iter()
        .filter(|event| event["event"] == "error" && event["code"] == "bazel_signalled")
        .filter_map(|event| event["message"].as_str())
        .collect();
    assert_eq!(
        stops,
        ["format", "lint", "typecheck"]
            .map(|phase| format!("Bazel terminated by signal; {phase} results are incomplete")),
        "{out}"
    );
    let finished = events.last().expect("last");
    assert_eq!(finished["event"], "command_finished", "{out}");
    assert_eq!(finished["exit_code"], 1i32, "{out}");
    assert_eq!(finished["results_complete"], false, "{out}");
}

#[test]
fn no_test_starts_after_a_stopped_shared_build() {
    let (code, events, out) = killed_check("stopped-build-tests", "//...", true);
    assert_eq!(code, 1i32, "{out}");
    let skipped: Vec<&Value> = events
        .iter()
        .filter(|event| event["code"] == "umbrella_phase_skipped")
        .map(|event| &event["message"])
        .collect();
    assert_eq!(
        skipped,
        ["test skipped after format failed to run its tools"],
        "{out}"
    );
}

#[test]
fn a_stopped_shared_build_without_events_skips_the_later_phases() {
    let (code, events, out) = killed_check("stopped-build-no-events", "//test:corpus", false);
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        by_phase(&events, "phase_finished", "exit_code"),
        [
            ("generate", &Value::from(0i32)),
            ("format", &Value::from(1i32)),
        ],
        "{out}"
    );
    assert_eq!(
        by_phase(&events, "error", "code"),
        [("format", &Value::from("bazel_signalled"))],
        "{out}"
    );
}
