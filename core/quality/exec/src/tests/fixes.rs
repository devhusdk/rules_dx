use super::{command, fix, plan, run_plan, running, stage, step, temp};
use crate::engine::ExecError;
use crate::execute;
use crate::schema::{
    Capture, CleanReport, Convergence, FILES, FixGroup, IF_CHANGED, PathTool, Report, Results, Run,
    SCRATCH,
};
use alloc::collections::BTreeMap;
use dx_testing::fake_tool;
use std::env;
use std::fs;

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
    execute(&planned, &root, &root, dx_test_wait::time_left(), None)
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
fn a_fixer_whose_jvm_did_not_start_fails_the_stage() {
    let err = noisy_fix_run("jvm", false, &[]).expect_err("no JVM");
    assert_eq!(
        err.0,
        "fake: the JVM did not start: Error occurred during initialization of VM\nUnable to load lib/modules"
    );
}

#[test]
fn a_fixer_that_crashed_fails_the_stage_and_one_that_refused_keeps_the_file() {
    let mut cases = vec![
        ("crash", &[0, 1][..], Report::None, false),
        ("crash", &[0, 1], Report::Files, false),
        ("crash", &[0, 1], Report::Json, true),
        ("crash", &[0, 2], Report::None, true),
        ("error", &[0, 70], Report::Json, false),
        ("error", &[0, 70], Report::Files, true),
        ("error", &[0, 1], Report::None, true),
        ("panic", &[0, 2], Report::None, true),
        ("fatal", &[0, 2], Report::None, true),
        ("bogus", &[0, 1, 2], Report::None, true),
        ("bogus", &[0, 64], Report::None, false),
    ];
    if cfg!(unix) {
        cases.push(("abort", &[0], Report::None, true));
    }
    for (index, (mode, codes, report, crashed)) in cases.into_iter().enumerate() {
        let root = temp(&format!("fixer_crash_{index}"));
        let mut failing = fix(mode, 24_000);
        failing.results = Results {
            codes: codes.to_vec(),
            phrases: Vec::new(),
            report,
        };
        let mut only = stage(&["a.toml"], Some(failing));
        only.checks = Vec::new();
        let planned = plan(&root, &[("a.toml", "low")], vec![only]);
        let changed = execute(&planned, &root, &root, dx_test_wait::time_left(), None)
            .map(|capture| capture.changed);
        let label = format!("{mode} {codes:?} {report:?}: {changed:?}");
        assert_eq!(changed.is_err(), crashed, "{label}");
        assert!(
            changed.is_err() || changed == Ok(BTreeMap::new()),
            "{label}"
        );
    }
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
fn an_argument_for_changed_files_reaches_only_runs_on_files_that_differ_from_the_source() {
    let root = temp("if_changed");
    let mut append = fix("append", 24_000);
    append.command = running(vec![
        fake_tool(),
        format!("{IF_CHANGED}error"),
        "append".to_owned(),
        FILES.to_owned(),
    ]);
    append.results.codes = vec![0, 70];
    let mut fixed = stage(&["a.toml"], Some(append));
    fixed.checks = Vec::new();
    let mut checked = stage(&["a.toml", "b.toml"], None);
    checked.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        format!("{IF_CHANGED}changed"),
        "source".to_owned(),
    ]))];
    let capture = run_plan(
        &root,
        &plan(
            &root,
            &[("a.toml", "a"), ("b.toml", "b")],
            vec![fixed, checked],
        ),
    );
    assert_eq!(
        (capture.changed, capture.rounds, capture.convergence),
        (
            BTreeMap::from([("a.toml".to_owned(), "a!".to_owned())]),
            2,
            Convergence::Stable
        )
    );
    let runs: Vec<(bool, Vec<&str>, String)> = capture
        .runs
        .iter()
        .map(|run| {
            (
                run.recheck,
                run.batch.iter().map(String::as_str).collect(),
                String::from_utf8_lossy(&run.stdout).trim().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        runs,
        [
            (false, vec!["a.toml", "b.toml"], "source".to_owned()),
            (true, vec!["b.toml"], "source".to_owned()),
            (true, vec!["a.toml"], "changed".to_owned()),
        ]
    );
}

#[test]
fn rounds_end_stable_oscillating_or_at_the_limit() {
    for (name, modes, limit, before, after, rounds, convergence) in [
        (
            "nothing to fix",
            &["upper"][..],
            4,
            "LOW",
            "LOW",
            1,
            Convergence::Stable,
        ),
        (
            "settled",
            &["upper"],
            4,
            "low",
            "LOW",
            2,
            Convergence::Stable,
        ),
        (
            "back at the source",
            &["flip"],
            4,
            "A",
            "A",
            2,
            Convergence::Oscillation,
        ),
        (
            "back at the source within one round",
            &["flip", "flip"],
            4,
            "A",
            "A",
            1,
            Convergence::Oscillation,
        ),
        (
            "back at an earlier round",
            &["upper", "flip"],
            4,
            "low",
            "LOW!",
            3,
            Convergence::Oscillation,
        ),
        (
            "a new text every round",
            &["append"],
            4,
            "A",
            "A!!!!",
            4,
            Convergence::IterationLimit,
        ),
        (
            "a change in the only round",
            &["upper"],
            1,
            "low",
            "LOW",
            1,
            Convergence::IterationLimit,
        ),
    ] {
        let root = temp("rounds");
        let stages = modes
            .iter()
            .map(|mode| stage(&["a.toml"], Some(fix(mode, 24_000))))
            .collect();
        let mut planned = plan(&root, &[("a.toml", before)], stages);
        planned.max_rounds = limit;
        let capture = run_plan(&root, &planned);
        let text = capture.changed.get("a.toml").map_or(before, String::as_str);
        assert_eq!(
            (text, capture.rounds, capture.convergence),
            (after, rounds, convergence),
            "{name}"
        );
    }
}

#[test]
fn a_file_that_never_settles_keeps_no_other_file_from_its_fix() {
    let root = temp("settles");
    let stages = vec![
        stage(&["a.toml", "b.toml"], Some(fix("upper", 24_000))),
        stage(&["b.toml"], Some(fix("append", 24_000))),
    ];
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "low"), ("b.toml", "b")], stages),
    );
    assert_eq!(
        (capture.rounds, capture.convergence),
        (4, Convergence::IterationLimit)
    );
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "LOW".to_owned()),
            ("b.toml".to_owned(), "B!!!!".to_owned()),
        ])
    );
}

#[test]
fn a_later_round_fixes_only_the_files_that_changed() {
    let root = temp("later_round");
    let mut one_file = fix("single", 24_000);
    one_file.results.codes = vec![0];
    one_file.clean_report = CleanReport::Blank;
    let mut first = stage(&["a.toml", "b.toml"], Some(one_file));
    first.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        String::new(),
    ]))];
    let second = stage(&["a.toml"], Some(fix("upper", 24_000)));
    let capture = run_plan(
        &root,
        &plan(
            &root,
            &[("a.toml", "low"), ("b.toml", "kept")],
            vec![first, second],
        ),
    );
    assert_eq!(
        (capture.rounds, capture.convergence),
        (2, Convergence::Stable)
    );
    assert_eq!(
        capture.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
}

#[test]
fn a_refused_fix_never_reaches_the_file() {
    for (name, sources, want) in [
        (
            "each file of a refused batch is fixed again from its source",
            &[("a.toml", "a"), ("b.toml", "b")][..],
            &[("a.toml", "a!"), ("b.toml", "b!")][..],
        ),
        (
            "a file that is refused again alone",
            &[("a.toml", "a"), ("b.toml", "refused")],
            &[("a.toml", "a!")],
        ),
        ("the only file", &[("a.toml", "refused")], &[]),
    ] {
        let root = temp("refused");
        let files: Vec<&str> = sources.iter().map(|source| source.0).collect();
        let mut planned = plan(
            &root,
            sources,
            vec![stage(&files, Some(fix("append", 24_000)))],
        );
        planned.max_rounds = 1;
        let changed: Vec<(String, String)> =
            run_plan(&root, &planned).changed.into_iter().collect();
        let owned: Vec<(String, String)> = want
            .iter()
            .map(|&(path, text)| (path.to_owned(), text.to_owned()))
            .collect();
        assert_eq!(changed, owned, "{name}");
    }
}

#[test]
fn a_fixer_that_writes_bytes_that_are_not_utf8_fails_the_stage() {
    let err = noisy_fix_run("binary", false, &[]).expect_err("not UTF-8");
    assert!(
        err.0.starts_with("fake: fixed file is not UTF-8: "),
        "{}",
        err.0
    );
}

#[test]
fn a_fixer_that_cannot_start_or_loses_the_file_fails_the_stage() {
    let root = temp("lost_fix");
    let absent = root.join("absent-tool").to_str().expect("utf8").to_owned();
    for (command, wanted) in [
        (running(vec![absent, FILES.to_owned()]), "fake: spawn: "),
        (command("delete"), "fake: re-read fixed file: "),
    ] {
        let mut broken = fix("upper", 24_000);
        broken.command = command;
        let mut only = stage(&["a.toml"], Some(broken));
        only.checks = Vec::new();
        let planned = plan(&root, &[("a.toml", "low")], vec![only]);
        let err = execute(&planned, &root, &root, dx_test_wait::time_left(), None)
            .expect_err("the fix failed");
        assert!(err.0.starts_with(wanted), "{}", err.0);
    }
}

#[test]
fn a_clean_stage_still_fixes_what_another_stage_changed() {
    for (name, first, second, before, rounds, after) in [
        (
            "an earlier stage in round one",
            "upper",
            "flip",
            "low",
            1,
            "LOW!",
        ),
        (
            "a later stage, seen in round two",
            "flip",
            "upper",
            "low",
            2,
            "LOW!",
        ),
        ("no other stage", "upper", "flip", "LOW", 1, "LOW"),
    ] {
        let root = temp("clean_stage");
        let stages = [first, second]
            .into_iter()
            .map(|mode| {
                let mut fixer = fix(mode, 24_000);
                let mut only = stage(&["a.toml"], None);
                if mode == "flip" {
                    fixer.clean_report = CleanReport::Blank;
                    let argv = vec![fake_tool(), "echo".to_owned(), String::new()];
                    only.checks = vec![step(running(argv))];
                }
                only.fix = Some(fixer);
                only
            })
            .collect();
        let mut planned = plan(&root, &[("a.toml", before)], stages);
        planned.max_rounds = rounds;
        let capture = run_plan(&root, &planned);
        let text = capture.changed.get("a.toml").map_or(before, String::as_str);
        assert_eq!(text, after, "{name}");
    }
}

#[test]
fn each_fix_group_takes_only_the_batch_files_it_names() {
    let root = temp("groups");
    let mut grouped = fix("upper", 24_000);
    grouped.groups = vec![
        FixGroup {
            command: command("single"),
            files: vec!["b.toml".to_owned(), "c.toml".to_owned()],
        },
        FixGroup {
            command: command("upper"),
            files: vec!["a.toml".to_owned()],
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

fn reported_fix_run(check: &[&str], clean_report: CleanReport) -> Capture {
    let root = temp(&format!("reported_{}", clean_report.name()));
    let mut fixer = fix("upper", 24_000);
    fixer.clean_report = clean_report;
    let mut only = stage(&["a.toml"], Some(fixer));
    let mut argv = vec![fake_tool()];
    argv.extend(check.iter().map(|&arg| arg.to_owned()));
    only.checks = vec![step(running(argv))];
    run_plan(&root, &plan(&root, &[("a.toml", "low")], vec![only]))
}

#[test]
fn a_clean_check_skips_the_fix_only_when_its_clean_report_proves_it() {
    let lowered = BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())]);
    let kept = BTreeMap::new();
    let messages = r#"[{"filePath":"a.toml","messages":[]}]"#;
    let found = r#"[{"filePath":"a.toml","messages":[{"ruleId":"x","fix":{"text":""}}]}]"#;
    let unfixable = r#"[{"filePath":"/s/a.toml","messages":[{"ruleId":"x"}]}]"#;
    let elsewhere = r#"[{"filePath":"/s/ba.toml","messages":[]}]"#;
    let formatted = r#"{"success":true,"files":[{"filename":"a.toml","formatted":true,"valid":true,"warnings":[]}]}"#;
    let unformatted = r#"{"success":false,"files":[{"filename":"a.toml","formatted":false,"valid":true,"warnings":[]}]}"#;
    let warned = r#"{"success":false,"files":[{"filename":"a.toml","formatted":true,"valid":true,"warnings":[{"category":"x"}]}]}"#;
    let formatted_only = r#"{"files":[{"path":"a.toml","formatted":true}]}"#;
    let parse_error = r#"{"files":[{"path":"a.toml","parse_errors":[{"line":1}]}]}"#;
    let invalid = r#"{"files":[{"path":"a.toml","formatted":true,"valid":false}]}"#;
    let cases: [(CleanReport, &[&str], &BTreeMap<String, String>); 19] = [
        (CleanReport::None, &["echo", messages], &lowered),
        (CleanReport::None, &["echo", ""], &lowered),
        (CleanReport::MessageList, &["echo", messages], &kept),
        (CleanReport::MessageList, &["echo", found], &lowered),
        (CleanReport::MessageList, &["echo", unfixable], &kept),
        (CleanReport::MessageList, &["echo", elsewhere], &lowered),
        (CleanReport::MessageList, &["echo", "not json"], &lowered),
        (CleanReport::Blank, &["echo", ""], &kept),
        (CleanReport::Blank, &["echo", "[]"], &kept),
        (CleanReport::Blank, &["echo", "a.toml:1: typo"], &lowered),
        (CleanReport::Blank, &["echo", messages], &lowered),
        (CleanReport::Blank, &["single", "a", "b"], &lowered),
        (CleanReport::FileStates, &["echo", formatted], &kept),
        (CleanReport::FileStates, &["echo", unformatted], &lowered),
        (CleanReport::FileStates, &["echo", warned], &lowered),
        (CleanReport::FileStates, &["echo", ""], &lowered),
        (CleanReport::FileStates, &["echo", formatted_only], &kept),
        (CleanReport::FileStates, &["echo", parse_error], &lowered),
        (CleanReport::FileStates, &["echo", invalid], &lowered),
    ];
    for (clean_report, check, want) in cases {
        assert_eq!(
            &reported_fix_run(check, clean_report).changed,
            want,
            "{clean_report:?} {check:?}"
        );
    }
}

#[test]
fn a_check_proves_clean_only_the_files_it_covers_and_does_not_name() {
    let texts = BTreeMap::from([
        ("a.toml".to_owned(), "a\n".to_owned()),
        ("d/b.toml".to_owned(), "b\n".to_owned()),
    ]);
    let both = ["a.toml", "d/b.toml"];
    let only_a = ["a.toml"];
    let staged = format!("{SCRATCH}/a.toml\n");
    let windows = format!("{SCRATCH}\\d\\b.toml\r\n");
    let every = format!("a.toml\n{SCRATCH}/d/b.toml\n");
    let cases = [
        (CleanReport::Listed, &both[..], Some(0), "", "", &both[..]),
        (CleanReport::Listed, &both, Some(0), "", "note", &both),
        (CleanReport::Listed, &both, Some(1), "", "", &[]),
        (
            CleanReport::Listed,
            &both,
            Some(1),
            &staged,
            "",
            &["d/b.toml"],
        ),
        (CleanReport::Listed, &both, Some(1), &windows, "", &only_a),
        (
            CleanReport::Listed,
            &both,
            Some(1),
            "./a.toml\n",
            "",
            &["d/b.toml"],
        ),
        (
            CleanReport::Listed,
            &both,
            Some(0),
            "a.toml\n",
            "",
            &["d/b.toml"],
        ),
        (CleanReport::Listed, &both, Some(1), &every, "", &[]),
        (
            CleanReport::Listed,
            &both,
            Some(1),
            &staged,
            "b:1: error",
            &[],
        ),
        (
            CleanReport::Listed,
            &both,
            Some(1),
            "a.toml\nc.toml\n",
            "",
            &[],
        ),
        (CleanReport::Listed, &both, None, &staged, "", &[]),
        (
            CleanReport::Exit,
            &both,
            Some(0),
            "2 files checked",
            "",
            &both,
        ),
        (CleanReport::Exit, &both, Some(1), "", "", &[]),
        (CleanReport::Exit, &both, None, "", "", &[]),
        (CleanReport::Rewrite, &only_a, Some(0), "a\n", "", &only_a),
        (CleanReport::Rewrite, &only_a, Some(0), "A\n", "", &[]),
        (CleanReport::Rewrite, &only_a, Some(1), "a\n", "", &[]),
        (CleanReport::Rewrite, &both, Some(0), "a\n", "", &[]),
        (CleanReport::Blank, &both, Some(1), &staged, "", &[]),
    ];
    for (report, batch, code, stdout, stderr, want) in cases {
        let run = Run {
            batch: batch.iter().map(|&path| path.to_owned()).collect(),
            code,
            stderr: stderr.as_bytes().to_vec(),
            stdout: stdout.as_bytes().to_vec(),
            ..Run::default()
        };
        let clean: Vec<&str> = report.clean_files(&run, &texts).into_iter().collect();
        assert_eq!(clean, want, "{report:?} {code:?} {stdout:?} {stderr:?}");
    }
}

#[test]
fn a_fix_takes_only_the_files_that_no_check_proved_clean() {
    for (name, report, budget, modes, want) in [
        (
            "the check names a.toml",
            CleanReport::Listed,
            None,
            &["names"][..],
            &["a.toml"][..],
        ),
        (
            "one process per file",
            CleanReport::Exit,
            Some(0),
            &["names"],
            &["a.toml"],
        ),
        (
            "a second check says nothing about b.toml",
            CleanReport::Listed,
            None,
            &["names", "check"],
            &["a.toml", "b.toml"],
        ),
        (
            "the report proves nothing",
            CleanReport::None,
            None,
            &["names"],
            &["a.toml", "b.toml"],
        ),
    ] {
        let root = temp("only_unproven");
        let mut fixer = fix("append", 24_000);
        fixer.clean_report = report;
        let mut only = stage(&["a.toml", "b.toml"], Some(fixer));
        only.check_budget = budget;
        only.checks = modes.iter().map(|mode| step(command(mode))).collect();
        let mut planned = plan(&root, &[("a.toml", "low"), ("b.toml", "HIGH")], vec![only]);
        planned.max_rounds = 1;
        let changed: Vec<String> = run_plan(&root, &planned).changed.into_keys().collect();
        assert_eq!(changed, want, "{name}");
    }
}

#[test]
fn a_stage_without_check_runs_still_fixes() {
    let root = temp("unchecked");
    let mut fixer = fix("upper", 24_000);
    fixer.clean_report = CleanReport::Blank;
    let mut only = stage(&["a.toml"], Some(fixer));
    only.checks = Vec::new();
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "low")], vec![only]));
    assert_eq!(
        capture.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
}

#[test]
fn a_config_that_is_also_checked_stays_staged_for_the_files_fixed_without_it() {
    let copy = || {
        running(vec![
            fake_tool(),
            "copy".to_owned(),
            format!("{SCRATCH}/cfg.toml"),
            FILES.to_owned(),
        ])
    };
    let mut one_by_one = fix("copy", 24_000);
    one_by_one.command = copy();
    one_by_one.results.codes = vec![0, 64];
    let mut grouped = fix("upper", 24_000);
    grouped.groups = vec![
        FixGroup {
            command: copy(),
            files: vec!["z.toml".to_owned()],
        },
        FixGroup {
            command: command("upper"),
            files: vec!["cfg.toml".to_owned()],
        },
    ];
    for (name, fixer, config_after) in [
        ("per_file_fallback", one_by_one, "low"),
        ("later_round", grouped, "LOW"),
    ] {
        let root = temp(name);
        let config = root.join("cfg.toml");
        fs::write(&config, "low").expect("config");
        let mut only = stage(&["cfg.toml", "z.toml"], Some(fixer));
        only.checks = Vec::new();
        only.tool_files = vec![(
            "cfg.toml".to_owned(),
            config.to_str().expect("utf8").to_owned(),
        )];
        let texts = [("cfg.toml", "low"), ("z.toml", "old")];
        let capture = run_plan(&root, &plan(&root, &texts, vec![only]));
        let after = |file: &str| capture.changed.get(file).map_or("low", String::as_str);
        assert_eq!(capture.convergence, Convergence::Stable, "{name}");
        assert_eq!(after("cfg.toml"), config_after, "{name}");
        assert_eq!(after("z.toml"), config_after, "{name}");
        assert!(capture.changed.contains_key("z.toml"), "{name}");
    }
}

#[test]
fn a_fixer_reads_the_context_that_the_check_reads() {
    let root = temp("fix_context");
    let module = root.join("module.toml");
    fs::write(&module, "context").expect("module");
    let mut fixer = fix("copy", 24_000);
    fixer.command = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}/lib/module.toml"),
        FILES.to_owned(),
    ]);
    fixer.results.codes = vec![0, 64];
    let mut only = stage(&["a.toml"], Some(fixer));
    only.checks = Vec::new();
    let mut planned = plan(&root, &[("a.toml", "old")], vec![only]);
    drop(planned.context.insert(
        "lib/module.toml".to_owned(),
        module.to_str().expect("utf8").to_owned(),
    ));
    assert_eq!(
        run_plan(&root, &planned).changed,
        BTreeMap::from([("a.toml".to_owned(), "context".to_owned())])
    );
}

#[test]
fn a_placeholder_stays_empty_when_the_context_has_its_file() {
    let root = temp("fix_placeholder");
    let module = root.join("module.toml");
    fs::write(&module, "context").expect("module");
    let mut fixer = fix("copy", 24_000);
    fixer.command = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}/module.toml"),
        FILES.to_owned(),
    ]);
    let mut only = stage(&["a.toml"], Some(fixer));
    only.checks = Vec::new();
    only.placeholders = vec!["module.toml".to_owned()];
    let mut planned = plan(&root, &[("a.toml", "old")], vec![only]);
    drop(planned.context.insert(
        "module.toml".to_owned(),
        module.to_str().expect("utf8").to_owned(),
    ));
    assert_eq!(
        run_plan(&root, &planned).changed,
        BTreeMap::from([("a.toml".to_owned(), String::new())])
    );
}
