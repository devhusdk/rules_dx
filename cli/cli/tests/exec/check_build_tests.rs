use super::test_support::*;
use core::cell::RefCell;
use dx_exec_core::common::{PhaseKind, PhaseRun};
use dx_exec_quality::check_build::SharedChecks;
use dx_exec_quality::execute_quality_phase;
use dx_plan::args;
use dx_plan::args::AffectedHandoff;
use dx_plan::args::{Command, Invocation};
use dx_plan::plan;
use dx_plan::resolve::RepositoryOptionsQuery;
use dx_testing::cli;
use serde_json::Value;
use std::fs;

const FORMAT_TARGET: &str = "//a:f";
const LINT_TARGET: &str = "//a:l";
const TYPECHECK_TARGET: &str = "//a:t";

type BothWays = ([Vec<(PhaseRun, String, String)>; 2], [Vec<Vec<String>>; 2]);

fn mixed(name: &str, lint_succeeds: bool) -> (Harness, Vec<(Option<&'static str>, String)>) {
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

fn both_ways(
    harness: &Harness,
    events: &[(Option<&'static str>, String)],
    words: &[&str],
) -> BothWays {
    both_ways_for(harness, events, &umbrella_invocation(harness, words))
}

fn both_ways_for(
    harness: &Harness,
    events: &[(Option<&'static str>, String)],
    inv: &Invocation,
) -> BothWays {
    let request = inv.umbrella_request().expect("umbrella request");
    let mut runs = [Vec::new(), Vec::new()];
    let mut builds = [Vec::new(), Vec::new()];
    for (way, mut shared) in [None, Some(SharedChecks::new(&request))]
        .into_iter()
        .enumerate()
    {
        let runner = AspectRunner {
            inner: harness.runner(),
            events: events.to_vec(),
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
    let (harness, events) = mixed("shared-same-output", true);
    let (runs, builds) = both_ways(&harness, &events, &["check", "--output=json"]);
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
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

#[test]
fn a_lint_failure_in_the_shared_build_leaves_format_and_typecheck_clean() {
    let (harness, events) = mixed("shared-lint-fails", false);
    let (runs, builds) = both_ways(&harness, &events, &["check", "--output=json"]);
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
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

fn affected_scopes(harness: &Harness) -> Invocation {
    let mut inv = umbrella_invocation(harness, &["check", "--output=json"]);
    inv.targets = cli::strings(&[FORMAT_TARGET, LINT_TARGET, TYPECHECK_TARGET]);
    inv.affected_handoff = Some(AffectedHandoff {
        format: cli::strings(&[FORMAT_TARGET]),
        lint: cli::strings(&[FORMAT_TARGET, LINT_TARGET]),
        typecheck: cli::strings(&[FORMAT_TARGET, LINT_TARGET, TYPECHECK_TARGET]),
        ..Default::default()
    });
    inv
}

fn every_target_events(
    harness: &Harness,
    failing: &[(&str, &'static str)],
) -> Vec<(Option<&'static str>, String)> {
    let mut events = Vec::new();
    for label in [FORMAT_TARGET, LINT_TARGET, TYPECHECK_TARGET] {
        for (aspect, tool) in [
            (FORMAT_ASPECT, "format"),
            (LINT_ASPECT, "lint"),
            (TYPECHECK_ASPECT, "typecheck"),
        ] {
            let finding = format!("{tool} finding on {label}");
            let success = !failing.contains(&(label, aspect));
            events.extend(target_aspect_events(
                harness, label, aspect, &finding, success,
            ));
        }
    }
    events
}

fn finding_messages(out: &str) -> Vec<String> {
    let mut messages: Vec<String> = json_events(out)
        .iter()
        .filter(|event| event["event"] == "diagnostic")
        .map(|event| event["message"].as_str().unwrap_or_default().to_owned())
        .collect();
    messages.sort();
    messages
}

#[test]
fn phases_with_different_targets_share_one_build_over_their_union() {
    let harness = Harness::umbrella_clean("shared-affected-union");
    let events = every_target_events(&harness, &[]);
    let (runs, builds) = both_ways_for(&harness, &events, &affected_scopes(&harness));
    let scopes: Vec<Vec<String>> = builds[0].iter().map(|argv| build_labels(argv)).collect();
    assert_eq!(
        scopes,
        [
            vec![FORMAT_TARGET],
            vec![FORMAT_TARGET, LINT_TARGET],
            vec![FORMAT_TARGET, LINT_TARGET, TYPECHECK_TARGET],
        ],
        "one build per phase on its own"
    );
    assert_eq!(builds[1].len(), 1, "one shared build: {:?}", builds[1]);
    assert_eq!(
        build_labels(&builds[1][0]),
        [FORMAT_TARGET, LINT_TARGET, TYPECHECK_TARGET]
    );
    assert_eq!(runs[1], runs[0]);
    assert_eq!(finding_messages(&runs[1][0].1), ["format finding on //a:f"]);
    assert_eq!(
        finding_messages(&runs[1][1].1),
        ["lint finding on //a:f", "lint finding on //a:l"]
    );
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

#[test]
fn a_failure_on_a_target_only_lint_selected_fails_only_lint() {
    let harness = Harness::umbrella_clean("shared-affected-lint-fails");
    let failing = [
        (LINT_TARGET, LINT_ASPECT),
        (TYPECHECK_TARGET, FORMAT_ASPECT),
    ];
    let events = every_target_events(&harness, &failing);
    let (runs, builds) = both_ways_for(&harness, &events, &affected_scopes(&harness));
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
            (1i32, PhaseKind::Findings)
        ]
    );
    let failed_targets = |out: &str| -> Vec<String> {
        json_events(out)
            .iter()
            .filter(|event| event["event"] == "build_failure")
            .map(|event| event["target"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    assert!(failed_targets(&runs[1][0].1).is_empty(), "{}", runs[1][0].1);
    let lint = failed_targets(&runs[1][1].1);
    assert!(!lint.is_empty(), "{}", runs[1][1].1);
    assert!(lint.iter().all(|target| target == LINT_TARGET), "{lint:?}");
    assert!(
        leftover_events(&harness).is_empty(),
        "no bep event files are left behind"
    );
}

#[test]
fn check_runs_generate_and_one_quality_build_with_every_command_aspect() {
    let harness = Harness::umbrella_clean("shared-two-builds");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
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

fn quality_set(argv: &[String]) -> Option<&str> {
    argv.iter()
        .rev()
        .find_map(|arg| arg.strip_prefix("--repo_env=DX_QUALITY_SET="))
}

#[test]
fn a_check_rerun_carries_the_last_quality_set_on_every_bazel_command() {
    let harness = Harness::umbrella_clean("rerun-quality-set");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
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
    let mut invocation = umbrella_invocation(&harness, &["check", "--output=json"]);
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
fn only_quality_commands_carry_the_remembered_quality_set() {
    let harness = Harness::umbrella_clean("remembered-set-commands");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let (code, out, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    for (words, carries) in [
        (&["check"][..], true),
        (&["lint", "//a:x"][..], true),
        (&["build", "//a:x"][..], false),
        (&["generate"][..], false),
    ] {
        let mut invocation = umbrella_invocation(&harness, words);
        dx_exec_quality::quality_set::carry_remembered(&mut invocation, &harness.workspace);
        assert_eq!(
            quality_set(invocation.raw_bazel_options()).is_some(),
            carries,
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
    let inv = umbrella_invocation(&harness, &["check", "--output=json"]);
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
fn the_shared_build_bundles_the_families_of_every_phase_scope() {
    let harness = Harness::umbrella_clean("shared-union-families");
    harness.write_source("docs/BUILD.bazel", "");
    harness.write_source("docs/guide.md", "# Guide\n");
    harness.write_source("tool/BUILD.bazel", "");
    harness.write_source("tool/main.sh", "true\n");
    let mut inv = umbrella_invocation(&harness, &["check", "--output=json"]);
    inv.targets = cli::strings(&["//docs:guide", "//tool:main"]);
    inv.affected_handoff = Some(AffectedHandoff {
        format: cli::strings(&["//docs:guide"]),
        lint: cli::strings(&["//docs:guide", "//tool:main"]),
        typecheck: cli::strings(&["//docs:guide", "//tool:main"]),
        ..Default::default()
    });
    let (_, builds) = both_ways_for(&harness, &[], &inv);
    let families = |argv: &[String]| -> Vec<String> {
        argv.iter()
            .find_map(|arg| arg.strip_prefix("--repo_env=DX_QUALITY_SET="))
            .expect("quality set")
            .split(',')
            .map(str::to_owned)
            .collect()
    };
    let format_alone = families(&builds[0][0]);
    assert!(
        format_alone.iter().any(|id| id == "markdown"),
        "{format_alone:?}"
    );
    assert!(
        !format_alone.iter().any(|id| id == "shell"),
        "{format_alone:?}"
    );
    let shared = families(&builds[1][0]);
    for id in ["markdown", "shell"] {
        assert!(shared.iter().any(|family| family == id), "{id}: {shared:?}");
    }
}

#[test]
fn a_clean_check_rerun_builds_nothing_until_a_source_changes() {
    let harness = Harness::umbrella_clean("clean-quality-rerun");
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    let quality_builds = || {
        harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.iter().any(|arg| arg.starts_with("--aspects=")))
            .count()
    };
    let phases = |out: &str| -> Vec<Value> {
        json_events(out)
            .into_iter()
            .filter(|event| event["event"] == "phase_finished")
            .map(|event| serde_json::json!([event["phase"], event["exit_code"], event["status"]]))
            .collect()
    };
    let (code, first, err) = harness.run(&["check", "--output=json"]);
    assert_eq!(code, 0i32, "{first}{err}");
    assert_eq!(quality_builds(), 1, "{first}");
    let (second_code, second, second_err) = harness.run(&["check", "--output=json"]);
    assert_eq!(second_code, 0i32, "{second}{second_err}");
    assert_eq!(
        quality_builds(),
        1,
        "an unchanged workspace builds nothing: {second}"
    );
    assert_eq!(phases(&second), phases(&first));
    harness.write_source("src/a.py", "x = 2\n");
    let (third_code, third, third_err) = harness.run(&["check", "--output=json"]);
    assert_eq!(third_code, 0i32, "{third}{third_err}");
    assert_eq!(
        quality_builds(),
        2,
        "an edited source is checked again: {third}"
    );
}
