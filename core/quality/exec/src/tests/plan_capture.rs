use super::{command, fix, plan, run_plan, stage, temp};
use crate::schema::{
    Capture, CleanReport, Convergence, ParsePlan, ParseStage, Plan, Report, Results, Run, Runfiles,
    SCHEMA_VERSION, SCRATCH, StdoutTo, Step, UpstreamReports,
};
use alloc::collections::BTreeMap;

#[test]
fn plan_and_capture_round_trip() {
    let root = temp("round_trip");
    let planned = plan(
        &root,
        &[("a.toml", "A")],
        vec![stage(&["a.toml"], Some(fix("upper", 9)))],
    );
    assert_eq!(
        Plan::from_json(planned.to_json().as_bytes()).expect("plan"),
        planned
    );
    let capture = Capture {
        changed: BTreeMap::from([("a".to_owned(), "b".to_owned())]),
        convergence: Convergence::IterationLimit,
        rounds: 3,
        runs: vec![Run {
            args: vec!["x".to_owned()],
            batch: vec!["a.toml".to_owned()],
            code: None,
            files: BTreeMap::from([(format!("{SCRATCH}/r.json"), vec![0xff, b'{'])]),
            optional: true,
            recheck: true,
            stage: 2,
            stderr: vec![0xff, 0],
            step: 1,
            stdout: b"ok".to_vec(),
        }],
    };
    assert_eq!(
        Capture::from_json(capture.to_json().as_bytes()).expect("capture"),
        capture
    );
    let mut budgeted = planned;
    budgeted.stages[0].check_budget = Some(24_000);
    budgeted.stages[0].checks.push(Step {
        files: None,
        command: command("stat"),
        if_ok: true,
        rendered: None,
        results: Results {
            codes: vec![0, 1],
            phrases: Vec::new(),
            report: Report::Json,
        },
        stdout_to: Some(StdoutTo {
            arm_template: true,
            path: format!("{SCRATCH}/out.txt"),
        }),
    });
    assert_eq!(
        Plan::from_json(budgeted.to_json().as_bytes()).expect("budgeted plan"),
        budgeted
    );
    let mut delegated = budgeted;
    delegated.stages[0].checks = Vec::new();
    delegated.stages[0].placeholders = vec!["b.toml".to_owned()];
    if let Some(ref mut planned_fix) = delegated.stages[0].fix {
        planned_fix.cell_sources = true;
        planned_fix.clean_report = CleanReport::FileStates;
        planned_fix.outputs_only = true;
        planned_fix.match_newlines = true;
        planned_fix.quiet_stderr = true;
        planned_fix.results = Results {
            codes: vec![0, 2],
            phrases: vec!["1 problem".to_owned()],
            report: Report::Files,
        };
        planned_fix.crash = vec!["# errors occurred:".to_owned()];
        planned_fix.command.make_dirs = vec![format!("{SCRATCH}/d")];
        planned_fix.command.make_files = vec![(format!("{SCRATCH}/f"), "t".to_owned())];
        planned_fix.command.outputs = vec![format!("{SCRATCH}/o")];
        planned_fix.command.runfiles = Runfiles::Own;
    }
    assert_eq!(
        Plan::from_json(delegated.to_json().as_bytes()).expect("delegated plan"),
        delegated
    );
    if let Some(ref mut planned_fix) = delegated.stages[0].fix {
        planned_fix.command.runfiles = Runfiles::OwnIfPresent;
    }
    assert_eq!(
        Plan::from_json(delegated.to_json().as_bytes()).expect("own-if-present plan"),
        delegated
    );
    let unknown = Plan::from_json(
        delegated
            .to_json()
            .replace("\"own_if_present\"", "\"shared\"")
            .as_bytes(),
    )
    .expect_err("unknown runfiles mode");
    assert_eq!(unknown.0, "unknown runfiles mode \"shared\"");
    let older = Plan::from_json(br#"{"schema_version":6}"#).expect_err("older schema");
    assert_eq!(older.0, format!("schema_version 6 is not {SCHEMA_VERSION}"));
}

#[test]
fn a_parse_plan_round_trips_and_refuses_another_schema() {
    let parse_plan = ParsePlan {
        capability: "lint".to_owned(),
        producer: "//pkg:src".to_owned(),
        resolves: BTreeMap::from([("dep/b.toml".to_owned(), "external/dep/b.toml".to_owned())]),
        siblings: BTreeMap::from([("docs/c.md".to_owned(), "docs/c.md".to_owned())]),
        sources: BTreeMap::from([("a.toml".to_owned(), "bazel-out/bin/a.toml".to_owned())]),
        stages: vec![
            ParseStage {
                classes: vec!["toml".to_owned()],
                config: Some("taplo.toml".to_owned()),
                files: vec!["a.toml".to_owned()],
                parsers: vec!["taplo".to_owned()],
                per_file_on_failure: true,
                subject: Some("layout".to_owned()),
                tool: "taplo".to_owned(),
                upstream: Some(UpstreamReports {
                    files: vec![("dx-fsc/net8.0/exit".to_owned(), "out/exit".to_owned())],
                    reports: vec!["out/net8.0.log".to_owned()],
                }),
            },
            ParseStage::default(),
        ],
    };
    assert_eq!(
        ParsePlan::from_json(parse_plan.to_json().as_bytes()).expect("parse plan"),
        parse_plan
    );
    for (bytes, error) in [
        (
            br#"{"schema_version":6}"#.as_slice(),
            format!("schema_version 6 is not {SCHEMA_VERSION}"),
        ),
        (b"[]".as_slice(), "parse plan is not an object".to_owned()),
        (
            parse_plan
                .to_json()
                .replace(r#""files":["a.toml"]"#, r#""files":"a.toml""#)
                .as_bytes(),
            "files is not an array".to_owned(),
        ),
    ] {
        assert_eq!(
            ParsePlan::from_json(bytes)
                .expect_err("malformed parse plan")
                .0,
            error
        );
    }
}

#[test]
fn a_stage_without_a_check_spawns_nothing() {
    let root = temp("no_check");
    let mut only = stage(&["a.toml"], None);
    only.checks = Vec::new();
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "low")], vec![only]));
    assert_eq!(capture.runs, Vec::<Run>::new());
    assert_eq!(capture.convergence, Convergence::Stable);
    assert!(capture.changed.is_empty());
}

#[test]
fn placeholders_hold_the_files_a_fix_spawn_does_not_rewrite() {
    let root = temp("placeholders");
    let mut only = stage(&["a.toml", "b.toml"], Some(fix("list", 0)));
    only.checks = Vec::new();
    only.placeholders = vec![
        "a.toml".to_owned(),
        "b.toml".to_owned(),
        "c.toml".to_owned(),
    ];
    let mut planned = plan(&root, &[("a.toml", "A"), ("b.toml", "BB")], vec![only]);
    planned.max_rounds = 1;
    let capture = run_plan(&root, &planned);
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "a.toml:1 b.toml:0 c.toml:0".to_owned()),
            ("b.toml".to_owned(), "a.toml:0 b.toml:2 c.toml:0".to_owned()),
        ])
    );
}
