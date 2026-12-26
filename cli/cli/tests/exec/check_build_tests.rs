use super::test_support::*;
use core::cell::RefCell;
use dx_exec_core::common::{PhaseKind, PhaseRun};
use dx_exec_quality::check_build::UmbrellaChecks;
use dx_exec_quality::execute_quality_phase;
use dx_plan::args::Command;
use dx_plan::plan;
use dx_plan::plan::{LINK_REQUEST_OUTPUT_GROUP, SKIP_OUTPUT_GROUP, UNRECOGNIZED_OUTPUT_GROUP};
use dx_plan::resolve::RepositoryOptionsQuery;
use dx_process::{ChildStatus, Runner};
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;

const ANALYSIS_KEEPING_HEAP: &str = "64000MB\n";
const SMALL_HEAP: &str = "4294MB\n";

type Events = Vec<(Option<&'static str>, String)>;

type BothWays = ([Vec<(PhaseRun, String, String)>; 2], [Vec<Vec<String>>; 2]);

struct EndedSharedBuild<R> {
    code: Option<i32>,
    inner: R,
    writes_events: bool,
}

impl<R: Runner> Runner for EndedSharedBuild<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let shared = argv.iter().any(|arg| arg.starts_with("--aspects="));
        let ended = ChildStatus::new(self.code, None);
        if shared && !self.writes_events {
            return Ok(ended);
        }
        let status = self.inner.run(argv, cwd, env)?;
        Ok(if shared { ended } else { status })
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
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
        || mixed_findings("shared-same-output", true),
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
fn unsafe_reports_the_unsafe_results_alone_and_within_a_check() {
    let setup = || {
        let (harness, mut events) = mixed_findings("shared-unsafe", true);
        harness.write_source("src/a.py", "x = 1\n");
        let result = harness.valid_result(vec![], vec![harness.replacement(b"unsafe_fix")]);
        let uri = write_bep_artifact(&harness, "lint-unsafe.pb", &result);
        for (_, line) in &mut events {
            let mut event: Value = serde_json::from_str(line).expect("event");
            if event["id"]["targetCompleted"]["aspect"] == LINT_ASPECT {
                event["completed"]["outputGroup"][1]["fileSets"][0]["id"] = "lint-unsafe".into();
                *line = event.to_string();
            }
        }
        let set = serde_json::json!({"id": {"namedSet": {"id": "lint-unsafe"}}, "namedSetOfFiles": {"files": [{"uri": uri}]}});
        events.insert(0, (Some(LINT_ASPECT), set.to_string()));
        (harness, events)
    };
    let words = ["check", "//test:corpus", "--diff", "--unsafe"];
    for (flags, patched) in [(&words[..3], false), (&words[..], true)] {
        let (runs, builds) = both_ways(setup, flags);
        assert_eq!([builds[0].len(), builds[1].len()], [3, 1], "{flags:?}");
        assert_eq!(runs[1], runs[0], "{flags:?}");
        let (_, out, err) = &runs[1][1];
        assert_eq!(
            out.contains("+unsafe_fix"),
            patched,
            "{flags:?}: {out}{err}"
        );
    }
}

#[test]
fn the_files_of_a_rule_dx_does_not_know_are_named_once_in_a_check() {
    let setup = || {
        let harness = Harness::umbrella_clean("unrecognized-rule");
        let mut events = Vec::new();
        for (index, aspect) in [FORMAT_ASPECT, LINT_ASPECT, TYPECHECK_ASPECT]
            .into_iter()
            .enumerate()
        {
            events.extend(aspect_events(&harness, aspect, "", true));
            let id = format!("unrecognized-{index}");
            let uri = write_bep_artifact(
                &harness,
                &id,
                b"perl_binary\ttools/a.pl\nperl_binary\tsrc/a.py\n",
            );
            events.push((
                Some(aspect),
                serde_json::json!({"id": {"namedSet": {"id": id}}, "namedSetOfFiles": {"files": [{"uri": uri}]}})
                    .to_string(),
            ));
            events.push((
                Some(aspect),
                serde_json::json!({
                    "id": {"targetCompleted": {"label": "//test:perl", "aspect": aspect}},
                    "completed": {"success": true, "outputGroup": [{"name": "dx_unrecognized", "fileSets": [{"id": id}]}]},
                })
                .to_string(),
            ));
        }
        (harness, events)
    };
    let (runs, _) = both_ways(
        setup,
        &["check", "//test:corpus", "//test:perl", "--output=json"],
    );
    let unchecked: Vec<Value> = runs[1]
        .iter()
        .flat_map(|run| json_events(&run.1))
        .filter(|event| event["code"] == "files_unchecked")
        .collect();
    assert_eq!(unchecked.len(), 1, "{runs:?}");
    assert_eq!(
        unchecked[0]["scope"],
        serde_json::json!(["tools/a.pl"]),
        "a file that a result covers is not named: {unchecked:?}"
    );
    assert!(
        unchecked[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("the rule perl_binary")),
        "{unchecked:?}"
    );
    let (text, _) = both_ways(setup, &["check", "//test:corpus", "//test:perl"]);
    assert!(
        text[1][0].2.contains(
            "dx: files_unchecked: dx did not check these files, because it does not know how the rule perl_binary uses them: tools/a.pl\nnext: declare these files"
        ),
        "{text:?}"
    );
}

#[test]
fn a_lint_failure_in_the_shared_build_leaves_format_and_typecheck_clean() {
    let (runs, builds) = both_ways(
        || mixed_findings("shared-lint-fails", false),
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
    let (harness, events) = mixed_findings("shared-umbrella-lint-fails", false);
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
    let runner = EndedSharedBuild {
        code: None,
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

struct Checked {
    code: i32,
    err: String,
    events: Vec<Value>,
    launched: Vec<Vec<String>>,
    out: String,
    quality: Vec<Vec<String>>,
}

fn check_ended_by(
    code: Option<i32>,
    (harness, events): (Harness, Events),
    words: &[&str],
    writes_events: bool,
) -> Checked {
    let runner = EndedSharedBuild {
        code,
        inner: AspectRunner {
            inner: harness.runner(),
            events,
            builds: RefCell::new(Vec::new()),
        },
        writes_events,
    };
    let inv = umbrella_invocation(&harness, words);
    let (exit, out, err) = harness.execute_with(&inv, &runner);
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
    Checked {
        code: exit,
        err,
        events: json_events(&out),
        launched: harness.build_argv.take(),
        out,
        quality: runner.inner.builds.take(),
    }
}

fn without_typecheck((harness, mut events): (Harness, Events)) -> (Harness, Events) {
    events.retain(|&(aspect, _)| aspect != Some(TYPECHECK_ASPECT));
    (harness, events)
}

fn killed_check(
    setup: (Harness, Events),
    scope: &str,
    writes_events: bool,
) -> (i32, Vec<Value>, String) {
    let ran = check_ended_by(
        None,
        without_typecheck(setup),
        &["check", scope, "--output=json"],
        writes_events,
    );
    assert_eq!(
        ran.quality.len(),
        usize::from(writes_events),
        "no quality build starts after the stop: {}{}",
        ran.out,
        ran.err
    );
    assert_eq!(
        ran.launched.len(),
        1,
        "only generate runs besides the stopped build: {}{}",
        ran.out,
        ran.err
    );
    (ran.code, ran.events, ran.out)
}

fn by_phase<'event>(
    events: &'event [Value],
    kind: &str,
    field: &str,
) -> Vec<(&'event str, &'event Value)> {
    events
        .iter()
        .filter(|event| event["event"] == kind)
        .map(|event| {
            let phase = event["correlation"]
                .as_str()
                .and_then(|correlation| correlation.strip_prefix("check/"))
                .unwrap_or_default();
            (phase, &event[field])
        })
        .collect()
}

#[test]
fn a_stopped_shared_build_reports_the_findings_it_finished() {
    let (code, events, out) = killed_check(
        mixed_findings("stopped-build-findings", true),
        "//test:corpus",
        true,
    );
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
    let setup = mixed_findings("stopped-build-tests", true);
    setup.0.query.script_info(ANALYSIS_KEEPING_HEAP);
    let (code, events, out) = killed_check(setup, "//...", true);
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
    let (code, events, out) = killed_check(
        mixed_findings("stopped-build-no-events", true),
        "//test:corpus",
        false,
    );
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

#[test]
fn a_shared_build_that_ends_without_usable_events_finishes_the_phase_once() {
    let unusable = serde_json::json!({
        "id": {"targetCompleted": {"label": "//test:corpus", "aspect": FORMAT_ASPECT}},
        "completed": {
            "success": true,
            "outputGroup": [{"name": "dx_results", "fileSets": [{"id": "absent"}]}],
        },
    });
    for (ended, writes_events, exit, errors, phases) in [
        (
            Some(37i32),
            false,
            37i32,
            ["server_crashed", "unreadable_bep"],
            &[("generate", 0i64), ("format", 37i64)][..],
        ),
        (
            Some(33i32),
            false,
            33i32,
            ["server_out_of_memory", "unreadable_bep"],
            &[("generate", 0i64), ("format", 33i64)],
        ),
        (
            Some(36i32),
            false,
            36i32,
            ["bazel_failed", "unreadable_bep"],
            &[("generate", 0i64), ("format", 36i64)],
        ),
        (
            None,
            true,
            1i32,
            ["bazel_signalled", "invalid_bep"],
            &[
                ("generate", 0i64),
                ("format", 1i64),
                ("lint", 1i64),
                ("typecheck", 1i64),
            ],
        ),
    ] {
        let harness = Harness::umbrella_clean("shared-build-unusable-events");
        let ran = check_ended_by(
            ended,
            (harness, vec![(Some(FORMAT_ASPECT), unusable.to_string())]),
            &["check", "//test:corpus", "--output=json"],
            writes_events,
        );
        assert_eq!(ran.code, exit, "{}{}", ran.out, ran.err);
        let format: Vec<(&Value, &Value)> = ran
            .events
            .iter()
            .filter(|event| event["correlation"] == "check/format")
            .filter_map(|event| match event["event"].as_str() {
                Some("error") => Some((&event["event"], &event["code"])),
                Some("phase_finished") => Some((&event["event"], &event["exit_code"])),
                _ => None,
            })
            .collect();
        assert_eq!(
            format,
            [
                (&Value::from("error"), &Value::from(errors[0])),
                (&Value::from("error"), &Value::from(errors[1])),
                (&Value::from("phase_finished"), &Value::from(exit)),
            ],
            "{}",
            ran.out
        );
        assert_eq!(phase_exits(&ran.events), phases, "{}", ran.out);
        let last = ran.events.last().expect("last");
        assert_eq!(last["event"], "command_finished", "{}", ran.out);
        assert_eq!(last["exit_code"], exit, "{}", ran.out);
    }
}

const PASSING: &str = "//a:passes";
const FAILING: &str = "//a:fails";
const UNFINISHED: &str = "//a:unfinished";

fn test_target(label: &str, builds: bool) -> Events {
    let summary = serde_json::json!({"testSummary": {"label": label}});
    let result = serde_json::json!({"testResult": {"label": label, "run": 1i32, "shard": 1i32, "attempt": 1i32}});
    [
        serde_json::json!({
            "id": {"targetConfigured": {"label": label}},
            "configured": {"targetKind": "rust_test rule", "testSize": "SMALL"},
        }),
        if builds {
            serde_json::json!({
                "id": {"targetCompleted": {"label": label}},
                "completed": {"success": true},
                "children": [result, summary],
            })
        } else {
            serde_json::json!({
                "id": {"targetCompleted": {"label": label}},
                "completed": {"success": false},
            })
        },
    ]
    .map(|event| (None, event.to_string()))
    .into()
}

fn finished_test(harness: &Harness, label: &str, passes: bool, lcov: Option<&str>) -> Events {
    let (status, case) = if passes {
        ("PASSED", "")
    } else {
        ("FAILED", r#"<failure message="no"/>"#)
    };
    let xml = write_bep_artifact(
        harness,
        &format!("{}.xml", label.trim_start_matches("//a:")),
        format!(
            r#"<testsuites><testsuite name="s"><testcase name="c">{case}</testcase></testsuite></testsuites>"#
        )
        .as_bytes(),
    );
    let mut entries = vec![("test.xml".to_owned(), xml)];
    if let Some(lcov) = lcov {
        let uri = write_bep_artifact(harness, "coverage.dat", lcov.as_bytes());
        entries.push(("test.lcov".to_owned(), uri));
    }
    let mut events = test_target(label, true);
    events.extend([
        (
            None,
            test_result_full_line(&TestResultArgs {
                attempt: 1,
                cached: None,
                configuration: None,
                duration_millis: None,
                entries: &entries,
                label,
                run: 1,
                shard: 1,
                status,
            }),
        ),
        (
            None,
            serde_json::json!({
                "id": {"testSummary": {"label": label}},
                "testSummary": {"overallStatus": status},
            })
            .to_string(),
        ),
    ]);
    events
}

fn tests_beside(
    (harness, mut events): (Harness, Events),
    finished: &[(&str, bool)],
) -> (Harness, Events) {
    for &(label, passes) in finished {
        events.extend(finished_test(&harness, label, passes, None));
    }
    (harness, events)
}

fn outcomes(events: &[Value]) -> Vec<(&str, &str)> {
    events_of_kind(events, "test_outcome")
        .into_iter()
        .map(|event| {
            (
                event["target"].as_str().unwrap_or_default(),
                event["status"].as_str().unwrap_or_default(),
            )
        })
        .collect()
}

fn passed_and_failed(events: &[Value]) -> Vec<(&str, u64, u64)> {
    by_phase(events, "phase_finished", "tests")
        .into_iter()
        .filter_map(|(phase, tests)| {
            Some((phase, tests["passed"].as_u64()?, tests["failed"].as_u64()?))
        })
        .collect()
}

fn phase_exits(events: &[Value]) -> Vec<(&str, i64)> {
    by_phase(events, "phase_finished", "exit_code")
        .into_iter()
        .map(|(phase, code)| (phase, code.as_i64().unwrap_or(-1)))
        .collect()
}

fn build_failure_phases(events: &[Value]) -> Vec<&str> {
    by_phase(events, "build_failure", "phase")
        .into_iter()
        .map(|(phase, _)| phase)
        .collect()
}

const WHOLE_CHECK: [&str; 3] = ["check", "//...", "--output=json"];

#[test]
fn a_check_that_drops_the_analysis_runs_the_tests_in_the_quality_build() {
    let setup = tests_beside(
        mixed_findings("joined-findings-and-failure", true),
        &[(PASSING, true), (FAILING, false)],
    );
    let ran = check_ended_by(Some(3), setup, &WHOLE_CHECK, true);
    let context = format!("{}{}", ran.out, ran.err);
    assert_eq!(ran.code, 1i32, "{context}");
    assert_eq!(ran.launched.len(), 1, "generate only: {:?}", ran.launched);
    let [joined] = ran.quality.as_slice() else {
        panic!("one Bazel command: {:?}", ran.quality);
    };
    expect_args_contain(joined, &["test", "--build_tests_only=false", "//..."]);
    let findings: Vec<&str> = events_of_kind(&ran.events, "diagnostic")
        .into_iter()
        .filter_map(|event| event["message"].as_str())
        .collect();
    assert_eq!(findings, ["format finding", "lint finding"], "{context}");
    assert_eq!(outcomes(&ran.events), [(FAILING, "failed")], "{context}");
    assert_eq!(
        passed_and_failed(&ran.events),
        [("test", 1, 1)],
        "{context}"
    );
    assert_eq!(
        phase_exits(&ran.events),
        [
            ("generate", 0),
            ("format", 1),
            ("lint", 1),
            ("typecheck", 0),
            ("test", 3),
        ],
        "{context}"
    );
    let started: Vec<&str> = by_phase(&ran.events, "phase_started", "phase")
        .into_iter()
        .map(|(phase, _)| phase)
        .collect();
    assert_eq!(
        started,
        ["generate", "format", "lint", "typecheck", "test"],
        "{context}"
    );
    let finished = ran.events.last().expect("last event");
    let walls: Vec<&Value> = finished["phases"]
        .as_array()
        .expect("phases")
        .iter()
        .map(|phase| &phase["phase"])
        .collect();
    assert_eq!(
        walls,
        ["generate", "build", "format", "lint", "typecheck", "test"],
        "{context}"
    );
}

#[test]
fn a_quality_failure_in_the_joined_build_fails_no_test() {
    let setup = tests_beside(
        mixed_findings("joined-lint-fails", false),
        &[(PASSING, true)],
    );
    let ran = check_ended_by(Some(1), setup, &WHOLE_CHECK, true);
    let context = format!("{}{}", ran.out, ran.err);
    assert_eq!(ran.code, 1i32, "{context}");
    assert_eq!(
        passed_and_failed(&ran.events),
        [("test", 1, 0)],
        "{context}"
    );
    assert_eq!(
        phase_exits(&ran.events),
        [
            ("generate", 0),
            ("format", 1),
            ("lint", 1),
            ("typecheck", 0),
            ("test", 0),
        ],
        "{context}"
    );
    assert_eq!(build_failure_phases(&ran.events), ["lint"], "{context}");
}

#[test]
fn a_test_that_does_not_build_fails_only_the_test_phase() {
    let harness = Harness::umbrella_clean("joined-test-unbuilt");
    let mut events: Events = [FORMAT_ASPECT, LINT_ASPECT, TYPECHECK_ASPECT]
        .into_iter()
        .flat_map(|aspect| aspect_events(&harness, aspect, "", true))
        .collect();
    events.extend(test_target(FAILING, false));
    let stderr = stderr_file(&harness, "unbuilt", "error: no such name\n");
    events.push((
        None,
        failed_action(FAILING, "c1", "Rustc", "out/fails", &stderr),
    ));
    let ran = check_ended_by(
        Some(1),
        tests_beside((harness, events), &[(PASSING, true)]),
        &WHOLE_CHECK,
        true,
    );
    let context = format!("{}{}", ran.out, ran.err);
    assert_eq!(ran.code, 1i32, "{context}");
    assert_eq!(build_failure_phases(&ran.events), ["test"], "{context}");
    assert_eq!(
        phase_exits(&ran.events),
        [
            ("generate", 0),
            ("format", 0),
            ("lint", 0),
            ("typecheck", 0),
            ("test", 1),
        ],
        "{context}"
    );
}

#[test]
fn a_stopped_joined_build_reports_its_findings_and_finished_tests() {
    let (harness, mut events) = tests_beside(
        without_typecheck(mixed_findings("joined-stopped", true)),
        &[(PASSING, true), (FAILING, false)],
    );
    events.extend(test_target(UNFINISHED, true));
    let ran = check_ended_by(None, (harness, events), &WHOLE_CHECK, true);
    let context = format!("{}{}", ran.out, ran.err);
    assert_eq!(ran.code, 1i32, "{context}");
    assert_eq!(ran.quality.len(), 1, "{context}");
    assert_eq!(ran.launched.len(), 1, "generate only: {context}");
    assert_eq!(
        by_phase(&ran.events, "diagnostic", "message"),
        [
            ("format", &Value::from("format finding")),
            ("lint", &Value::from("lint finding")),
        ],
        "{context}"
    );
    assert_eq!(outcomes(&ran.events), [(FAILING, "failed")], "{context}");
    assert!(
        ran.err
            .contains(&format!("dx: test: not finished: {UNFINISHED}\n")),
        "{context}"
    );
    assert_eq!(
        phase_exits(&ran.events),
        [
            ("generate", 0),
            ("format", 1),
            ("lint", 1),
            ("typecheck", 1),
            ("test", 1),
        ],
        "{context}"
    );
    let finished = ran.events.last().expect("last event");
    assert_eq!(finished["results_complete"], false, "{context}");
}

#[test]
fn every_host_that_drops_the_analysis_joins_the_tests_whatever_its_heap() {
    for (heap, ci) in [
        ("", false),
        (SMALL_HEAP, false),
        (SMALL_HEAP, true),
        (ANALYSIS_KEEPING_HEAP, true),
    ] {
        let harness = Harness::umbrella_clean("tests-joined-by-heap");
        harness.query.script_info(heap);
        let (_, out, err) = harness.run_with_ci(&WHOLE_CHECK, ci);
        let builds = harness.build_argv.take();
        let [_, joined] = builds.as_slice() else {
            panic!("generate and one joined command: {heap:?} {ci} {builds:?} {out}{err}");
        };
        expect_args_contain(joined, &["test", "//..."]);
        assert!(
            joined.iter().any(|arg| arg.starts_with("--aspects=")),
            "{heap:?} {ci} {joined:?}"
        );
    }
}

#[test]
fn the_tests_keep_their_own_command_where_a_joined_one_would_not_fit() {
    let filtered = ["check", "//...", "--output=json", "--", "--test_filter=one"];
    for (words, large_heap) in [(&WHOLE_CHECK[..], true), (&filtered[..], false)] {
        let harness = Harness::umbrella_clean("tests-on-their-own");
        if large_heap {
            harness.query.script_info(ANALYSIS_KEEPING_HEAP);
        } else {
            harness.query.script_stdout("");
        }
        let events: Events = [FORMAT_ASPECT, LINT_ASPECT, TYPECHECK_ASPECT]
            .into_iter()
            .flat_map(|aspect| aspect_events(&harness, aspect, "", true))
            .collect();
        let ran = check_ended_by(Some(0), (harness, events), words, true);
        let context = format!("{words:?}: {}{}", ran.out, ran.err);
        let [quality] = ran.quality.as_slice() else {
            panic!("{context}");
        };
        expect_args_contain(quality, &["build"]);
        let [_, tests] = ran.launched.as_slice() else {
            panic!("generate and the tests: {context}");
        };
        expect_args_contain(tests, &["test", "//..."]);
    }
}

const COVERED_CHECK: [&str; 4] = ["check", "--coverage", "//...", "--output=json"];
const COLLECTORLESS: &str = "//a:collectorless";

fn sources_manifest(harness: &Harness, label: &str, set: &str, path: &str) -> Events {
    let manifest = format!("v2 cell linux_x86_64\nprod source {path}\n");
    write_manifest_sources(harness, &manifest);
    let uri = write_bep_artifact(harness, &format!("{set}.txt"), manifest.as_bytes());
    vec![
        (None, sources_set(set, &uri)),
        (None, sources_completed(label, true, set)),
    ]
}

#[test]
fn a_check_with_coverage_runs_every_test_once_in_the_quality_build() {
    let (harness, mut events) = mixed_findings("joined-coverage", true);
    events.extend(sources_manifest(&harness, "//a:lib", "s1", "src/a.py"));
    events.extend(finished_test(
        &harness,
        PASSING,
        true,
        Some("SF:src/a.py\nDA:1,1\nend_of_record\n"),
    ));
    events.extend(finished_test(&harness, COLLECTORLESS, true, None));
    let ran = check_ended_by(Some(0), (harness, events), &COVERED_CHECK, true);
    let context = format!("{}{}", ran.out, ran.err);
    assert_eq!(ran.launched.len(), 1, "generate only: {context}");
    let [joined] = ran.quality.as_slice() else {
        panic!("one Bazel command: {:?}", ran.quality);
    };
    expect_args_contain(joined, &["coverage", "--build_tests_only=false", "//..."]);
    let filters: Vec<&str> = joined
        .iter()
        .filter_map(|arg| arg.strip_prefix("--test_tag_filters="))
        .collect();
    assert_eq!(filters, [""], "no test is left out: {joined:?}");
    assert_eq!(
        phase_exits(&ran.events),
        [
            ("generate", 0),
            ("format", 1),
            ("lint", 1),
            ("typecheck", 0),
            ("coverage", 0),
        ],
        "{context}"
    );
    assert_eq!(
        passed_and_failed(&ran.events),
        [("coverage", 2, 0)],
        "{context}"
    );
}

#[test]
fn a_check_with_coverage_builds_the_check_targets_and_names_their_owner() {
    let kinds = ["format", "lint", "typecheck"];
    let harness = Harness::umbrella_clean("coverage-check-targets");
    *harness.query.rules.borrow_mut() = check_target_rules(&kinds);
    let mut events = sources_manifest(&harness, "//a:lib", "s1", "src/a.py");
    events.extend(finished_test(
        &harness,
        PASSING,
        true,
        Some("SF:src/a.py\nDA:1,1\nend_of_record\n"),
    ));
    for kind in kinds {
        let findings = if kind == "lint" {
            vec![Harness::diagnostic("unused", false)]
        } else {
            vec![]
        };
        events.extend(check_target_events(
            &harness,
            &format!("//p:x.{kind}"),
            findings,
        ));
    }
    let ran = check_ended_by(Some(0), (harness, events), &COVERED_CHECK, true);
    let context = format!("{}{}", ran.out, ran.err);
    let [joined] = ran.quality.as_slice() else {
        panic!("one Bazel command: {:?}", ran.quality);
    };
    for kind in kinds {
        let (built, left_out) = (format!("//p:x.{kind}"), format!("//p:hand.{kind}"));
        expect_args_contain(joined, &["coverage", &built]);
        assert!(!joined.contains(&left_out), "{joined:?}");
        assert!(!ran.out.contains(&built), "{context}");
    }
    let findings = events_of_kind(&ran.events, "diagnostic");
    assert_eq!(findings.len(), 1, "{context}");
    assert!(findings[0].to_string().contains("//p:x"), "{context}");
    assert_eq!(
        phase_exits(&ran.events),
        [
            ("generate", 0),
            ("format", 0),
            ("lint", 1),
            ("typecheck", 0),
            ("coverage", 0),
        ],
        "{context}"
    );
}

#[test]
fn what_only_coverage_finds_fails_only_the_coverage_phase() {
    for (name, minimum, owned, advisory, code, coverage) in [
        ("missed-minimum", 100, Some("src/a.py"), false, 0, 1),
        ("missed-minimum-advisory", 100, Some("src/a.py"), true, 0, 0),
        ("unreported-source", 50, Some("src/b.py"), false, 0, 1),
        (
            "unreported-source-advisory",
            50,
            Some("src/b.py"),
            true,
            0,
            0,
        ),
        ("met-minimum-advisory", 50, Some("src/a.py"), true, 0, 0),
        ("no-manifest", 1, None, false, 1, 1),
        ("no-manifest-advisory", 1, None, true, 1, 1),
    ] {
        let harness = Harness::umbrella_clean(&format!("joined-{name}"));
        coverage_minimums(&harness, &format!("coverage_min = {minimum}"));
        let reports = dx_test_scratch::tempdir("dx-exec-test-coverage-report-");
        let report = reports.path().join("sources.json");
        let sources = format!("--report=sources={}", report.display());
        let mut args = COVERED_CHECK.to_vec();
        args.push(&sources);
        if advisory {
            args.push("--no-coverage-min");
        }
        let mut events: Events = [FORMAT_ASPECT, LINT_ASPECT, TYPECHECK_ASPECT]
            .into_iter()
            .flat_map(|aspect| aspect_events(&harness, aspect, "", true))
            .collect();
        if let Some(path) = owned {
            events.extend(sources_manifest(&harness, "//a:lib", "s1", path));
        } else {
            events.push((None, sources_completed("//a:lib", false, "s1")));
        }
        events.extend(finished_test(
            &harness,
            PASSING,
            true,
            Some("SF:src/a.py\nDA:1,1\nDA:2,0\nend_of_record\n"),
        ));
        let ran = check_ended_by(Some(code), (harness, events), &args, true);
        let context = format!("{name}: {}{}", ran.out, ran.err);
        assert_eq!(ran.code, coverage, "{context}");
        assert_eq!(ran.quality.len(), 1, "{context}");
        assert_eq!(
            phase_exits(&ran.events),
            [
                ("generate", 0),
                ("format", 0),
                ("lint", 0),
                ("typecheck", 0),
                ("coverage", i64::from(coverage)),
            ],
            "{context}"
        );
        let verdict = fs::read(&report).ok().map(|bytes| {
            let written: Value = serde_json::from_slice(&bytes).expect("sources");
            (
                written["status"].as_str().map(str::to_owned),
                written["minimum"].as_u64(),
            )
        });
        let status = if name.starts_with("met-") {
            "pass"
        } else {
            "fail"
        };
        assert_eq!(
            verdict,
            Some((Some(status.to_owned()), Some(minimum))),
            "{context}"
        );
    }
}

#[test]
fn a_listed_file_that_is_missing_fails_the_check_and_is_named() {
    for group in [
        SKIP_OUTPUT_GROUP,
        UNRECOGNIZED_OUTPUT_GROUP,
        LINK_REQUEST_OUTPUT_GROUP,
    ] {
        let mut harness = Harness::new(group);
        let missing = harness.temp.join("not-downloaded.txt");
        harness.raw_bep = Some(vec![
            serde_json::json!({
                "id": {"namedSet": {"id": "0"}},
                "namedSetOfFiles": {"files": [{"uri": format!("file://{}", missing.display())}]},
            })
            .to_string(),
            serde_json::json!({
                "id": {"targetCompleted": {"label": "//docs:readme"}},
                "completed": {"success": true, "outputGroup": [{"name": group, "fileSets": [{"id": "0"}]}]},
            })
            .to_string(),
        ]);
        let (code, stdout, stderr) = harness.run(&["lint", "--online"]);
        assert_ne!(code, 0i32, "{group}: {stdout}\n{stderr}");
        assert!(
            stderr.contains("dx: invalid_bep: invalid build events: unreadable artifact")
                && stderr.contains("not-downloaded.txt"),
            "{group}: {stdout}\n{stderr}"
        );
    }
}
