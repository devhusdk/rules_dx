use super::{command, fix, plan, run_plan, running, stage, step, temp};
use crate::engine::ExecError;
use crate::schema::{Capture, FILES, Rendered, Results, SCRATCH, StdoutTo, Step};
use crate::{execute, run, run_cli};
use dx_testing::{CommandExt as _, fake_tool};
use std::fs;
use std::path::{MAIN_SEPARATOR, Path};
use std::process::Command;

#[test]
fn cli_writes_the_capture() {
    let root = temp("cli");
    let planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
    let plan_path = root.join("plan.json");
    fs::write(&plan_path, planned.to_json()).expect("plan");
    let capture_path = root.join("capture.json");
    let utf8_args = |items: &[&Path]| {
        items
            .iter()
            .map(|item| item.to_str().expect("utf8").to_owned())
            .collect::<Vec<_>>()
    };
    let mut argv = vec!["--plan".to_owned()];
    argv.extend(utf8_args(&[&plan_path]));
    argv.push("--capture".to_owned());
    argv.extend(utf8_args(&[&capture_path]));
    let code = { run_cli(&argv) };
    assert_eq!(code, 0i32);
    let capture = Capture::from_json(&fs::read(&capture_path).expect("capture")).expect("parse");
    assert_eq!(capture.runs.len(), 1usize);
}

#[test]
fn a_run_without_its_plan_or_capture_says_what_is_wrong() {
    let root = temp("cli_errors");
    let planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
    let path = |name: &str| root.join(name).to_str().expect("utf8").to_owned();
    let (good, absent) = (path("plan.json"), path("absent.json"));
    fs::write(&good, planned.to_json()).expect("plan");
    let unwritable = root.join("absent").join("capture.json");
    let unwritable = unwritable.to_str().expect("utf8");
    for (argv, message) in [
        (&[][..], "usage: ".to_owned()),
        (&["--plan", &good], "usage: ".to_owned()),
        (
            &["--plan", &good, "--capture"],
            "--capture needs a value\nusage: ".to_owned(),
        ),
        (
            &["--plan", &absent, "--capture", "c.json"],
            format!("cannot read {absent}: "),
        ),
        (
            &["--plan", &good, "--capture", unwritable],
            format!("cannot write {unwritable}: "),
        ),
    ] {
        let owned: Vec<String> = argv.iter().map(|&arg| arg.to_owned()).collect();
        let err = run(&owned).expect_err("a bad command line");
        assert!(err.starts_with(&message), "{argv:?}: {err}");
    }
}

#[test]
fn the_binary_refuses_an_unknown_argument() {
    let output = Command::new(dx_testing::env_file("DX_QUALITY_EXEC"))
        .arg("quality_exec")
        .arg("--bogus")
        .run_output()
        .expect("run quality_exec");
    dx_testing::assert_exit_code(&output, 1);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown argument --bogus"), "{stderr}");
}

#[test]
fn cli_writes_one_capture_per_plan_of_a_batch() {
    let root = temp("cli_batch");
    let mut argv = Vec::new();
    let mut captures = Vec::new();
    for (name, text) in [("a", "A"), ("b", "B")] {
        let file = format!("{name}.toml");
        let planned = plan(
            &root,
            &[(file.as_str(), text)],
            vec![stage(&[file.as_str()], None)],
        );
        let plan_path = root.join(format!("{name}-plan.json"));
        fs::write(&plan_path, planned.to_json()).expect("plan");
        let capture_path = root.join(format!("{name}-capture.json"));
        argv.extend([
            "--plan".to_owned(),
            plan_path.to_str().expect("utf8").to_owned(),
            "--capture".to_owned(),
            capture_path.to_str().expect("utf8").to_owned(),
        ]);
        captures.push(capture_path);
    }
    assert_eq!(run_cli(&argv), 0i32);
    for capture_path in captures {
        let capture =
            Capture::from_json(&fs::read(&capture_path).expect("capture")).expect("parse");
        assert_eq!(capture.runs.len(), 1usize, "{}", capture_path.display());
    }
}

#[test]
fn cli_reads_its_arguments_from_a_params_file() {
    let root = temp("cli_params");
    let planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
    let plan_path = root.join("plan.json");
    fs::write(&plan_path, planned.to_json()).expect("plan");
    let capture_path = root.join("capture.json");
    let params = root.join("exec.params");
    let lines = [
        "--plan",
        plan_path.to_str().expect("utf8"),
        "--capture",
        capture_path.to_str().expect("utf8"),
    ];
    fs::write(&params, lines.join("\n")).expect("params");
    let flagfile = format!("@{}", params.to_str().expect("utf8"));
    assert_eq!(run_cli(&[flagfile]), 0i32);
    let capture = Capture::from_json(&fs::read(&capture_path).expect("capture")).expect("parse");
    assert_eq!(capture.runs.len(), 1usize);
}

#[test]
fn a_failed_step_skips_the_later_steps_that_need_it_to_pass() {
    let root = temp("step_order");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.check_budget = Some(0);
    let needing = |mode: &str| Step {
        files: None,
        command: command(mode),
        results: Results::default(),
        if_ok: true,
        rendered: None,
        stdout_to: None,
    };
    only.checks = vec![
        step(command("check")),
        needing("stat"),
        needing("stat"),
        step(command("single")),
    ];
    let plan = plan(&root, &[("a.toml", "low"), ("b.toml", "UP")], vec![only]);
    let capture = run_plan(&root, &plan);
    let sep = MAIN_SEPARATOR;
    let ran: Vec<(String, Option<i32>)> = capture
        .runs
        .iter()
        .map(|run| (run.args.join(" "), run.code))
        .collect();
    let first = format!("{SCRATCH}{sep}a.toml");
    let second = format!("{SCRATCH}{sep}b.toml");
    assert_eq!(
        ran,
        vec![
            (format!("check {first}"), Some(1i32)),
            (format!("single {first}"), Some(0i32)),
            (format!("check {second}"), Some(0i32)),
            (format!("stat {second}"), Some(0i32)),
            (format!("stat {second}"), Some(0i32)),
            (format!("single {second}"), Some(0i32)),
        ]
    );
    assert_eq!(capture.runs[3].stdout, b"UP\n");
}

#[test]
fn a_gated_step_follows_the_step_just_before_it_not_an_earlier_failure() {
    let sep = MAIN_SEPARATOR;
    let source = format!("{SCRATCH}{sep}a.toml");
    let on_source = |mode: &str| running(vec![fake_tool(), mode.to_owned(), source.clone()]);
    let rendered = Step {
        rendered: Some(Rendered {
            chart_root: "chart".to_owned(),
            docs: format!("{SCRATCH}{sep}docs"),
            from: format!("{SCRATCH}{sep}manifests.yaml"),
        }),
        ..step(running(vec![
            fake_tool(),
            "stat".to_owned(),
            FILES.to_owned(),
        ]))
    };
    let cases = [("plain", step(on_source("stat"))), ("rendered", rendered)];
    for (name, passing) in cases {
        let root = temp(&format!("step_gate_{name}"));
        let mut only = stage(&["a.toml", "manifests.yaml"], None);
        only.checks = vec![
            step(on_source("check")),
            passing,
            Step {
                if_ok: true,
                ..step(on_source("stat"))
            },
        ];
        let plan = plan(
            &root,
            &[
                ("a.toml", "low"),
                (
                    "manifests.yaml",
                    "---\n# Source: c/templates/b.yaml\nkind: B\n",
                ),
            ],
            vec![only],
        );
        let capture = run_plan(&root, &plan);
        let codes: Vec<Option<i32>> = capture.runs.iter().map(|run| run.code).collect();
        assert_eq!(codes, vec![Some(1i32), Some(0i32), Some(0i32)], "{name}");
        assert_eq!(
            capture.runs.last().map(|run| run.stdout.as_slice()),
            Some(&b"low\n"[..]),
            "{name}: the gated step ran"
        );
    }
}

fn staged_stdout(
    mode: &str,
    content: &str,
    arm_template: bool,
) -> Result<(Capture, String), ExecError> {
    let root = temp("step_stdout");
    let sep = MAIN_SEPARATOR;
    let listing = format!("{SCRATCH}{sep}dx-steps{sep}listing.txt");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![
        Step {
            files: None,
            command: running(vec![
                fake_tool(),
                mode.to_owned(),
                format!("{SCRATCH}{sep}a.toml"),
            ]),
            results: Results::default(),
            if_ok: false,
            rendered: None,
            stdout_to: Some(StdoutTo {
                arm_template,
                path: listing.clone(),
            }),
        },
        step(running(vec![
            fake_tool(),
            "stat".to_owned(),
            listing.clone(),
        ])),
    ];
    let plan = plan(&root, &[("a.toml", content)], vec![only]);
    let capture = execute(&plan, &root, &root, dx_test_wait::time_left(), None)?;
    Ok((capture, listing))
}

#[test]
fn a_step_reads_the_stdout_an_earlier_step_wrote() {
    let (capture, listing) = staged_stdout("stat", "low", false).expect("steps");
    let [ref wrote, ref read] = *capture.runs.as_slice() else {
        panic!("two runs: {:?}", capture.runs)
    };
    assert_eq!(wrote.code, Some(0i32));
    assert_eq!(wrote.stdout, b"low\n");
    assert_eq!(read.args, vec!["stat".to_owned(), listing]);
    assert_eq!(read.code, Some(0i32));
    assert_eq!(read.stdout, b"low\n\n");
}

#[test]
fn a_later_step_reads_the_resources_of_an_arm_template_as_a_list() {
    let symbolic = r#"{"resources":{"a":{"existing":true},"b":{}}}"#;
    let (capture, _listing) = staged_stdout("stat", symbolic, true).expect("steps");
    let [ref wrote, ref read] = *capture.runs.as_slice() else {
        panic!("two runs: {:?}", capture.runs)
    };
    assert_eq!(wrote.stdout, format!("{symbolic}\n").into_bytes());
    assert_eq!(read.stdout, b"{\n  \"resources\": [\n    {}\n  ]\n}\n");
    let cut = staged_stdout("stat", "{", true).expect_err("a cut template");
    assert!(cut.0.contains("ARM template"), "{}", cut.0);
}

#[test]
fn a_failed_step_leaves_its_stdout_unwritten() {
    let (capture, _listing) = staged_stdout("check", "low", false).expect("steps");
    let [ref failed, ref read] = *capture.runs.as_slice() else {
        panic!("two runs: {:?}", capture.runs)
    };
    assert_eq!(failed.code, Some(1i32));
    assert!(
        !failed.stdout.is_empty(),
        "the failed step printed its finding"
    );
    assert_eq!(
        read.stdout, b"missing\n",
        "the failed step's stdout was not kept"
    );
}

fn rendered_step(manifests: &str) -> Capture {
    let root = temp("step_rendered");
    let sep = MAIN_SEPARATOR;
    let listing = format!("{SCRATCH}{sep}dx-steps{sep}rendered.yaml");
    let mut only = stage(&["chart/templates/a.yaml", "manifests.yaml"], None);
    only.checks = vec![
        Step {
            files: None,
            command: running(vec![
                fake_tool(),
                "stat".to_owned(),
                format!("{SCRATCH}{sep}manifests.yaml"),
            ]),
            results: Results::default(),
            if_ok: false,
            rendered: None,
            stdout_to: Some(listing.clone().into()),
        },
        Step {
            files: None,
            command: running(vec![fake_tool(), "stat".to_owned(), FILES.to_owned()]),
            results: Results::default(),
            if_ok: true,
            rendered: Some(Rendered {
                chart_root: "chart".to_owned(),
                docs: format!("{SCRATCH}{sep}docs"),
                from: listing,
            }),
            stdout_to: None,
        },
    ];
    let plan = plan(
        &root,
        &[
            ("chart/templates/a.yaml", "x"),
            ("manifests.yaml", manifests),
        ],
        vec![only],
    );
    run_plan(&root, &plan)
}

#[test]
fn a_rendered_step_runs_once_for_owned_documents_and_once_per_other_file() {
    let capture = rendered_step(
        "---\n# Source: c/templates/a.yaml\nkind: A\n---\n# Source: c/templates/other.yaml\nkind: B\n---\n# Source: c/templates/empty.yaml\n",
    );
    let outputs: Vec<String> = capture
        .runs
        .iter()
        .map(|run| String::from_utf8_lossy(&run.stdout).into_owned())
        .collect();
    assert_eq!(
        capture.runs.len(),
        3,
        "the stat, one owned batch and one other batch: {outputs:?}"
    );
    assert!(
        outputs.get(1).is_some_and(|out| out.contains("kind: A")),
        "owned: {outputs:?}"
    );
    assert!(
        outputs.get(2).is_some_and(|out| out.contains("kind: B")),
        "other: {outputs:?}"
    );
    for run in capture.runs.iter().skip(1) {
        assert_eq!(
            run.args.len(),
            2,
            "one document per batch here: {:?}",
            run.args
        );
        assert!(
            run.args[1].ends_with("0.yaml"),
            "documents are numbered per batch: {:?}",
            run.args
        );
    }
}

#[test]
fn one_failing_batch_fails_the_whole_rendered_step() {
    let manifests = "---\n# Source: c/templates/a.yaml\nkind: A\n---\n# Source: c/templates/a.yaml\nkind: B\n---\n# Source: c/templates/other.yaml\nkind: C\n";
    let outcome = |result_codes: &[i32]| {
        let root = temp("step_rendered_fails");
        let rendered = Step {
            rendered: Some(Rendered {
                chart_root: "chart".to_owned(),
                docs: "${scratch}/docs".to_owned(),
                from: "${scratch}/manifests.yaml".to_owned(),
            }),
            results: Results {
                codes: result_codes.to_vec(),
                ..Results::default()
            },
            ..step(command("single"))
        };
        let needing = Step {
            if_ok: true,
            ..step(command("stat"))
        };
        let mut only = stage(&["chart/templates/a.yaml", "manifests.yaml"], None);
        only.checks = vec![rendered, needing];
        let sources = [
            ("chart/templates/a.yaml", "x"),
            ("manifests.yaml", manifests),
        ];
        let planned = plan(&root, &sources, vec![only]);
        execute(&planned, &root, &root, dx_test_wait::time_left(), None)
    };
    let codes: Vec<Option<i32>> = outcome(&[])
        .expect("any code is a result")
        .runs
        .iter()
        .map(|run| run.code)
        .collect();
    assert_eq!(codes, [Some(2i32), Some(0i32)]);
    let err = outcome(&[0, 1]).expect_err("2 is not a result code");
    assert_eq!(err.0, "fake: check exited 2, not a result code [0, 1]");
}

#[test]
fn a_rendered_step_is_skipped_without_rendered_output() {
    let root = temp("step_rendered_missing");
    let sep = MAIN_SEPARATOR;
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![Step {
        files: None,
        command: running(vec![fake_tool(), "stat".to_owned(), FILES.to_owned()]),
        results: Results::default(),
        if_ok: false,
        rendered: Some(Rendered {
            chart_root: String::new(),
            docs: format!("{SCRATCH}{sep}docs"),
            from: format!("{SCRATCH}{sep}never.yaml"),
        }),
        stdout_to: None,
    }];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert!(capture.runs.is_empty(), "no spawn: {:?}", capture.runs);
}

#[test]
fn every_run_names_its_stage_step_pass_and_batch() {
    let root = temp("run_origin");
    let fixed = stage(&["a.toml"], Some(fix("upper", 0)));
    let mut checked = stage(&["b.toml", "c.toml"], None);
    checked.checks = vec![step(command("check")), step(command("single"))];
    checked.per_file_on_failure = true;
    let planned = plan(
        &root,
        &[("a.toml", "low"), ("b.toml", "low"), ("c.toml", "UP")],
        vec![fixed, checked],
    );
    let capture = run_plan(&root, &planned);
    let origins: Vec<(u64, u64, bool, Vec<String>)> = capture
        .runs
        .iter()
        .map(|run| (run.stage, run.step, run.recheck, run.batch.clone()))
        .collect();
    let pass = |recheck: bool| {
        let both = vec!["b.toml".to_owned(), "c.toml".to_owned()];
        let one = |rel: &str| vec![rel.to_owned()];
        vec![
            (0, 0, recheck, one("a.toml")),
            (1, 0, recheck, both.clone()),
            (1, 1, recheck, both),
            (1, 0, recheck, one("b.toml")),
            (1, 1, recheck, one("b.toml")),
            (1, 0, recheck, one("c.toml")),
            (1, 1, recheck, one("c.toml")),
        ]
    };
    assert_eq!(origins, [pass(false), pass(true)].concat());
}

#[test]
fn a_step_that_names_its_files_records_them_as_its_batch() {
    let root = temp("step_files");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.checks = ["a.toml", "b.toml"]
        .into_iter()
        .map(|rel| Step {
            files: Some(vec![rel.to_owned()]),
            ..step(command("check"))
        })
        .collect();
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "b")], vec![only]),
    );
    let batches: Vec<(u64, Vec<String>)> = capture
        .runs
        .iter()
        .map(|run| (run.step, run.batch.clone()))
        .collect();
    assert_eq!(
        batches,
        [
            (0, vec!["a.toml".to_owned()]),
            (1, vec!["b.toml".to_owned()])
        ]
    );
}
