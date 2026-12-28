use super::runners::FailFrom;
use super::support::launched_phases;
use super::support::staged_runner;
use super::support::umbrella_invocation;
use crate::pass::Pass;
use crate::pass::Passes;
use crate::test_support::Harness;
use core::cell::Cell;
use core::cell::RefCell;
use dx_adopt::SourceTree;
use dx_adopt::load_graph::walk_workspace;
use dx_cli_testing::CheckRunner;
use dx_cli_testing::graph_rule;
use dx_cli_testing::intended_modify;
use dx_cli_testing::intended_witness;
use dx_cli_testing::mixed_findings;
use dx_cli_testing::plan_summaries;
use dx_digest::blake3;
use dx_exec_core::common::PhaseKind;
use dx_plan::args::UmbrellaRequest;
use dx_process::Runner;
use std::fs;
use std::path::PathBuf;

const SOURCE: &str = "src/a.py";

fn request(harness: &Harness, words: &[&str]) -> UmbrellaRequest {
    umbrella_invocation(harness, words)
        .umbrella_request()
        .expect("umbrella request")
}

fn run_pass(harness: &Harness, runner: &dyn Runner, words: &[&str]) -> Pass {
    let request = request(harness, words);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let pass = Passes::new(&request, &harness.env(runner, &mut out, &mut err)).run();
    assert!(out.is_empty() && err.is_empty(), "a pass only buffers");
    pass
}

fn kinds(pass: &Pass) -> Vec<(&'static str, Option<PhaseKind>)> {
    pass.phases
        .iter()
        .map(|phase| (phase.phase.name(), phase.run.map(|run| run.kind)))
        .collect()
}

fn messages(pass: &Pass) -> Vec<(&'static str, Vec<&str>)> {
    pass.phases
        .iter()
        .filter_map(|phase| {
            let findings = phase.findings.as_ref()?;
            let found = findings
                .status
                .iter()
                .map(|finding| finding.message.as_str())
                .collect();
            Some((phase.phase.name(), found))
        })
        .collect()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("text")
}

fn lists(harness: &Harness, wanted: &str) -> bool {
    let mut found = false;
    walk_workspace(&harness.workspace, &[".git"], |_name, path, _dir| {
        found = path == wanted;
        found
    })
    .expect("walk");
    found
}

#[test]
fn a_pass_runs_every_phase_after_findings_and_keeps_them_with_their_digests() {
    let (mut harness, events) = mixed_findings("pass-findings", true);
    harness.generate_code = Some(1i32);
    harness.patch = Some(b"--- a\n+++ b\n".to_vec());
    harness.intended = Some(intended_witness(
        "check",
        true,
        &intended_modify("src/BUILD.bazel", b"old\n", b"new\n"),
        "",
    ));
    let runner = CheckRunner {
        builds: RefCell::new(Vec::new()),
        events,
        inner: harness.runner(),
    };
    let pass = run_pass(&harness, &runner, &["check", "//test:corpus"]);
    assert_eq!(
        kinds(&pass),
        [
            ("generate", Some(PhaseKind::Findings)),
            ("format", Some(PhaseKind::Findings)),
            ("lint", Some(PhaseKind::Findings)),
            ("typecheck", Some(PhaseKind::Clean)),
        ],
        "{}{}",
        text(&pass.out),
        text(&pass.err)
    );
    assert!(pass.complete() && pass.readable);
    assert_eq!(
        messages(&pass),
        [
            ("format", vec!["format finding"]),
            ("lint", vec!["lint finding"]),
            ("typecheck", vec![]),
        ]
    );
    let digest = blake3(&fs::read(harness.workspace.join(SOURCE)).expect("source"));
    for phase in &pass.phases[1..] {
        let findings = phase.findings.as_ref().expect("findings");
        assert_eq!(findings.original_digests.get(SOURCE), Some(&digest));
    }
    assert_eq!(runner.builds.borrow().len(), 1, "one build for all phases");
}

#[test]
fn a_pass_writes_nothing_even_when_the_request_applies() {
    let harness = Harness::umbrella_findings("pass-read-only");
    let pass = run_pass(
        &harness,
        &harness.runner(),
        &["check", "--apply", "//test:corpus"],
    );
    let lint = pass.phases[2].findings.as_ref().expect("lint findings");
    assert_eq!(lint.changes.len(), 1);
    assert_eq!(lint.changes[0].path, SOURCE);
    assert_eq!(
        fs::read(harness.workspace.join(SOURCE)).expect("source"),
        b"x = 1\n"
    );
}

#[test]
fn a_pass_reports_an_incomplete_phase_and_still_runs_the_next() {
    let (harness, events) = mixed_findings("pass-incomplete", false);
    let runner = CheckRunner {
        builds: RefCell::new(Vec::new()),
        events,
        inner: harness.runner(),
    };
    let pass = run_pass(&harness, &runner, &["check", "//test:corpus"]);
    let complete: Vec<(&str, bool)> = pass
        .phases
        .iter()
        .map(|phase| (phase.phase.name(), phase.complete()))
        .collect();
    assert_eq!(
        complete,
        [
            ("generate", true),
            ("format", true),
            ("lint", false),
            ("typecheck", true),
        ],
        "{:?}: {}",
        kinds(&pass),
        text(&pass.err)
    );
    assert!(!pass.complete());
}

#[test]
fn a_pass_names_the_phases_it_could_not_run() {
    let harness = Harness::umbrella_clean("pass-stopped");
    for (from, scope, want) in [
        (
            1,
            "//test:corpus",
            [
                ("generate", Some(PhaseKind::Clean)),
                ("format", Some(PhaseKind::Host)),
                ("lint", None),
                ("typecheck", None),
            ],
        ),
        (
            0,
            "no/such/dir",
            [
                ("generate", Some(PhaseKind::Selection)),
                ("format", None),
                ("lint", None),
                ("typecheck", None),
            ],
        ),
    ] {
        let runner = FailFrom {
            code: 37,
            from,
            inner: harness.runner(),
            launches: Cell::new(0),
            to: None,
        };
        let pass = run_pass(&harness, &runner, &["check", scope]);
        assert_eq!(kinds(&pass), want, "{}", text(&pass.err));
        assert!(!pass.complete());
        assert!(!pass.err.is_empty(), "the problem is kept for the caller");
    }
}

#[test]
fn a_second_pass_sees_the_files_that_changed_after_the_first() {
    let mut harness = Harness::umbrella_clean("pass-again");
    let source = harness.workspace.join(SOURCE);
    harness.write_source(
        "BUILD.bazel",
        "load(\"@rules_dx//core:defs.bzl\", \"yaml_library\")\n",
    );
    harness.write_source("test/BUILD.bazel", "");
    harness
        .query
        .stand_checked(&["//src:a.py", "//test:BUILD.bazel"]);
    harness.write_source(SOURCE, "y = 1\n");
    let after = harness.valid_result(vec![Harness::diagnostic("after", false)], vec![]);
    harness.write_source(SOURCE, "x = 1\n");
    let before = harness.valid_result(vec![Harness::diagnostic("before", false)], vec![]);
    drop(harness.results.insert("//test:corpus".to_owned(), before));
    let later: Vec<(PathBuf, Vec<u8>)> = harness
        .staged_artifacts()
        .into_iter()
        .map(|entry| (entry.0, after.clone()))
        .collect();
    let runner = staged_runner(&harness, later, harness.intended.clone(), 2);
    let request = request(&harness, &["check", "//test/..."]);
    let tree = SourceTree::settled(&harness.workspace);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut env = harness.env(&runner, &mut out, &mut err);
    env.tree = &tree;
    let mut passes = Passes::new(&request, &env);

    let first = passes.run();
    assert_eq!(messages(&first)[1], ("lint", vec!["before"]));
    assert!(!first.unplaced_files, "{}", text(&first.err));

    assert!(!lists(&harness, "test/new.yaml"));

    fs::write(&source, "y = 1\n").expect("edit");
    harness.write_source("test/new.yaml", "a: 1\n");
    let second = passes.run();
    assert_eq!(messages(&second)[1], ("lint", vec!["after"]));
    let lint = second.phases[2].findings.as_ref().expect("lint findings");
    assert_eq!(lint.original_digests.get(SOURCE), Some(&blake3(b"y = 1\n")));
    assert!(second.unplaced_files, "{}", text(&second.err));
    assert!(lists(&harness, "test/new.yaml"));
    assert_eq!(
        launched_phases(&harness).len(),
        4,
        "each pass generates and builds"
    );
}

#[test]
fn a_second_pass_loads_the_rule_graph_again() {
    let harness = Harness::umbrella_clean("pass-graph");
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    let lib = graph_rule("//pkg:lib", &["//pkg:a.py"], &[]);
    let new = graph_rule("//pkg:new", &["//pkg:a.py"], &[]);
    harness.query.stand_checks(&["//pkg:lib", "//pkg:new"]);
    harness.query.script_graph(std::slice::from_ref(&lib));
    harness.query.script_graph(&[lib, new]);
    let runner = harness.runner();
    let request = request(&harness, &["check", "--output=text", "pkg/a.py"]);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut passes = Passes::new(&request, &harness.env(&runner, &mut out, &mut err));
    for owners in ["//pkg:lib", "//pkg:lib //pkg:new"] {
        let pass = passes.run();
        let shown = text(&pass.out);
        assert_eq!(
            plan_summaries(&shown)[1..],
            ["format analysis", "lint analysis", "typecheck analysis"].map(|work| (work, owners)),
            "{shown}{}",
            text(&pass.err)
        );
    }
}
