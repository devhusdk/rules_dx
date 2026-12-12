use super::{command, fix, plan, run_plan, running, stage, step, temp};
use crate::engine::ExecError;
use crate::execute;
use crate::schema::{Capture, Convergence, FixGroup, PathTool};
use alloc::collections::BTreeMap;
use core::time::Duration;
use dx_testing::fake_tool;
use std::env;

#[test]
fn a_match_newlines_fix_keeps_a_file_without_carriage_returns_without_them() {
    for (before, kept) in [("a\nb\n", "a\nb\n"), ("a\r\nb\n", "a\r\nb\r\n")] {
        let root = temp("newlines");
        let mut crlf = fix("crlf", 24_000);
        crlf.match_newlines = true;
        let mut only = stage(&["a.toml"], Some(crlf));
        only.checks = Vec::new();
        let capture = run_plan(&root, &plan(&root, &[("a.toml", before)], vec![only]));
        let want = if kept == before {
            BTreeMap::new()
        } else {
            BTreeMap::from([("a.toml".to_owned(), kept.to_owned())])
        };
        assert_eq!(capture.changed, want, "{before:?}");
    }
}

fn noisy_fix_run(mode: &str, quiet: bool, crash: &[&str]) -> Result<Capture, ExecError> {
    let root = temp(&format!("{mode}_{quiet}"));
    let mut noisy = fix(mode, 24_000);
    noisy.quiet_stderr = quiet;
    noisy.crash = crash.iter().map(|&pattern| pattern.to_owned()).collect();
    let mut only = stage(&["a.toml"], Some(noisy));
    only.checks = Vec::new();
    let planned = plan(&root, &[("a.toml", "low")], vec![only]);
    execute(&planned, &root, &root, Duration::from_secs(60))
}

#[test]
fn a_quiet_stderr_fix_keeps_the_file_when_the_fixer_writes_to_stderr() {
    let loud = noisy_fix_run("noisy", false, &[]).expect("loud fix");
    assert_eq!(
        loud.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
    let quiet = noisy_fix_run("noisy", true, &[]).expect("quiet fix");
    assert_eq!(quiet.changed, BTreeMap::new());
    let silent = noisy_fix_run("upper", true, &[]).expect("silent fix");
    assert_eq!(
        silent.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
}

#[test]
fn a_crash_pattern_fails_the_stage_with_the_matching_stderr_line() {
    let err =
        noisy_fix_run("crash", false, &["* never *", "# errors occurred:"]).expect_err("crash");
    assert_eq!(err.0, "fake: fixer crashed: 3 errors occurred:");
    let wildcard =
        noisy_fix_run("crash", false, &["*cop was inspecting *"]).expect_err("wildcard crash");
    assert_eq!(
        wildcard.0,
        "fake: fixer crashed: An error occurred while Style/Foo cop was inspecting a.toml."
    );
    let unmatched = noisy_fix_run("crash", false, &["# error occurred:", "1 errors occurred:"])
        .expect("no pattern matches");
    assert_eq!(unmatched.changed, BTreeMap::new());
}

#[test]
fn path_tools_become_wrappers_on_a_path_that_replaces_any_other() {
    let root = temp("path_tools");
    let mut only = stage(&["a.toml"], None);
    let wrapper = |name: &str| {
        if cfg!(windows) {
            format!("{name}.cmd")
        } else {
            name.to_owned()
        }
    };
    let mut check = running(vec![
        fake_tool(),
        "path-run".to_owned(),
        wrapper("first"),
        wrapper("second"),
    ]);
    check.env.push(("PATH".to_owned(), "/ambient".to_owned()));
    let first = PathTool {
        name: "first".to_owned(),
        binary: fake_tool(),
        args: vec!["env".to_owned()],
        ..PathTool::default()
    };
    let second = PathTool {
        name: "second".to_owned(),
        binary: fake_tool(),
        args: vec!["env".to_owned(), "PATH".to_owned()],
        ..PathTool::default()
    };
    check.path_tools = vec![first, second];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.code, Some(0));
    let out = String::from_utf8_lossy(&run.stdout);
    let (path, rest) = out.split_once('|').expect("path");
    assert!(
        path.ends_with("dx-path-tools") && env::split_paths(path).count() == 1usize,
        "{path}"
    );
    assert_eq!(rest.trim(), "");
}

#[test]
fn a_fix_is_captured_and_checked_again() {
    let root = temp("fix");
    let plan = plan(
        &root,
        &[("a.toml", "low"), ("b.toml", "UP")],
        vec![stage(&["a.toml", "b.toml"], Some(fix("upper", 24_000)))],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(capture.convergence, Convergence::Stable);
    assert_eq!(capture.rounds, 2);
    assert_eq!(
        capture.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
    let codes: Vec<Option<i32>> = capture.runs.iter().map(|run| run.code).collect();
    assert_eq!(codes, vec![Some(1i32), Some(0i32)]);
}

#[test]
fn a_fix_that_flips_back_is_an_oscillation() {
    let root = temp("flip");
    let plan = plan(
        &root,
        &[("a.toml", "A")],
        vec![stage(&["a.toml"], Some(fix("flip", 24_000)))],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(capture.convergence, Convergence::Oscillation);
    assert_eq!(capture.rounds, 2);
    assert!(capture.changed.is_empty());
}

#[test]
fn a_rejected_batch_retries_each_file_alone() {
    let root = temp("single");
    let plan = plan(
        &root,
        &[("a.toml", "a"), ("b.toml", "b")],
        vec![stage(&["a.toml", "b.toml"], Some(fix("single", 24_000)))],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "A".to_owned()),
            ("b.toml".to_owned(), "B".to_owned())
        ])
    );
}

#[test]
fn each_fix_group_takes_only_the_batch_files_it_names() {
    let root = temp("groups");
    let mut grouped = fix("upper", 24_000);
    grouped.groups = vec![
        FixGroup {
            command: command("upper"),
            files: vec!["a.toml".to_owned()],
        },
        FixGroup {
            command: command("single"),
            files: vec!["b.toml".to_owned(), "c.toml".to_owned()],
        },
    ];
    let names = ["a.toml", "b.toml", "c.toml", "d.toml"];
    let capture = run_plan(
        &root,
        &plan(
            &root,
            &[
                ("a.toml", "a"),
                ("b.toml", "b"),
                ("c.toml", "c"),
                ("d.toml", "d"),
            ],
            vec![stage(&names, Some(grouped))],
        ),
    );
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "A".to_owned()),
            ("b.toml".to_owned(), "B".to_owned()),
            ("c.toml".to_owned(), "C".to_owned()),
        ])
    );
}

#[test]
fn a_zero_budget_spawns_one_file_at_a_time() {
    let root = temp("budget");
    let mut only = stage(&["a.toml", "b.toml"], Some(fix("single", 0)));
    only.fix.as_mut().expect("fix").accept = vec![0i32];
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "b")], vec![only]),
    );
    assert_eq!(capture.changed.len(), 2);
}

#[test]
fn per_file_on_failure_adds_optional_runs() {
    let root = temp("per_file");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.per_file_on_failure = true;
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "B")], vec![only]),
    );
    let optional: Vec<(bool, Option<i32>)> = capture
        .runs
        .iter()
        .map(|run| (run.optional, run.code))
        .collect();
    assert_eq!(
        optional,
        vec![(false, Some(1i32)), (true, Some(1i32)), (true, Some(0i32))]
    );
}

fn reported_fix_run(report: &str, clean_skips_fix: bool) -> Capture {
    let root = temp(&format!("reported_{clean_skips_fix}"));
    let mut fixer = fix("upper", 24_000);
    fixer.clean_skips_fix = clean_skips_fix;
    let mut only = stage(&["a.toml"], Some(fixer));
    only.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        report.to_owned(),
    ]))];
    run_plan(&root, &plan(&root, &[("a.toml", "low")], vec![only]))
}

#[test]
fn a_clean_check_skips_the_fix_only_when_the_stage_asks_for_it() {
    let lowered = BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())]);
    let clean = r#"[{"filePath":"a.toml","messages":[]}]"#;
    let found = r#"[{"filePath":"a.toml","messages":[{"ruleId":"x"}]}]"#;
    assert_eq!(reported_fix_run(clean, false).changed, lowered);
    assert_eq!(reported_fix_run(clean, true).changed, BTreeMap::new());
    assert_eq!(reported_fix_run(found, true).changed, lowered);
    assert_eq!(reported_fix_run("not json", true).changed, lowered);
}
