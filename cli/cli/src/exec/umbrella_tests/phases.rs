use super::super::PhaseCollector;
use super::super::Run;
use super::super::UMBRELLA_PHASES;
use super::super::execute_test_phase;
use super::super::test_phases;
use super::support::umbrella_invocation;
use crate::exec::test_support::Harness;
use crate::exec::test_support::TestResultArgs;
use crate::exec::test_support::test_result_full_line;
use crate::exec::test_support::write_bep_artifact;
use alloc::collections::BTreeSet;
use core::slice;
use dx_exec_core::common::PhaseEffects;
use dx_exec_core::common::PhaseKind;
use dx_plan::args::AffectedHandoff;
use dx_plan::args::BuildMode;
use dx_plan::args::Command;
use dx_plan::plan::BAZEL_SETTINGS;
use dx_plan::plan::WorkflowVerb;
use dx_plan::resolve::ResolvedScope;
use dx_plan::resolve::SelectionContext;

fn setting_args(argv: &[String]) -> BTreeSet<String> {
    argv.iter()
        .filter(|arg| arg.starts_with("--@"))
        .cloned()
        .collect()
}

#[test]
fn umbrella_phases_and_test_share_the_bazel_settings() {
    let resolved = ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: dx_process::Scope::Repository,
        targets: Vec::new(),
    };
    let shared: BTreeSet<String> = BAZEL_SETTINGS.iter().map(ToString::to_string).collect();
    let mut argvs = Vec::new();
    for phase in UMBRELLA_PHASES {
        let plan = if phase == Command::Generate {
            dx_plan::plan::plan_generate(&resolved, &[], true, &[], Some("/tmp/dx.patch"))
        } else {
            dx_plan::plan::plan_build(phase, &resolved, &[], "/tmp/bep.json", &[])
        };
        argvs.push((format!("{phase:?}"), plan.expect("phase plan").argv));
    }
    let docs =
        dx_plan::plan::plan_docs(&resolved, &[], "/tmp/bep.json", &[], None).expect("docs plan");
    argvs.push(("docs".to_owned(), docs.argv));
    let test = dx_plan::plan::plan_workflow(
        WorkflowVerb::Test,
        &resolved,
        &[],
        Some("/tmp/bep.json"),
        Some(BuildMode::Dev),
        &[],
    )
    .expect("test plan");
    argvs.push(("test".to_owned(), test.argv));
    let build_mode = BuildMode::Dev;
    let label = "//app:bin".to_owned();
    let planned = [
        (
            "run",
            dx_plan::plan::plan_run(&label, &[], &[], build_mode, &[]),
        ),
        (
            "run build",
            dx_plan::plan::plan_run_build(slice::from_ref(&label), &[], build_mode, &[]),
        ),
        (
            "deploy build",
            dx_plan::plan::plan_deploy_build(&label, build_mode, &[]),
        ),
        (
            "deploy run",
            dx_plan::plan::plan_deploy_run(&label, &[], build_mode, &[]),
        ),
    ];
    for (name, plan) in planned {
        argvs.push((name.to_owned(), plan.expect("plan").argv));
    }
    let plan = dx_plan::plan::plan_managed(
        Command::Sync,
        &dx_setup::SetupScope::Repository,
        &[],
        "/tmp/bep.json",
        &[],
    )
    .expect("managed plan");
    argvs.push(("sync".to_owned(), plan.argv));
    let selection = SelectionContext::for_test_execution(BuildMode::Dev, &[], &[]);
    let cquery = selection
        .selection_argv("cquery", &[], "tests(//...)")
        .expect("cquery argv");
    argvs.push(("cquery".to_owned(), cquery));
    for entry in &argvs {
        let (name, argv) = (&entry.0, &entry.1);
        assert_eq!(setting_args(argv), shared, "{name}: {argv:?}");
    }
    let query = selection
        .selection_argv("query", &[], "tests(//...)")
        .expect("query argv");
    assert!(setting_args(&query).is_empty(), "{query:?}");
}

#[test]
fn phase_results_complete_follows_kind() {
    let collect = |code: i32, kind: PhaseKind| {
        let mut collector = PhaseCollector::default();
        for phase in UMBRELLA_PHASES {
            collector.plan(phase, phase.name());
        }
        collector.plan(Command::Test, "test");
        for index in 0..UMBRELLA_PHASES.len() {
            collector.record_exit(index, 0, PhaseKind::Clean);
        }
        collector.record_exit(UMBRELLA_PHASES.len(), code, kind);
        collector.skip_remaining(String::new());
        collector.collect();
        collector
    };
    let findings = collect(3i32, PhaseKind::Findings);
    assert!(findings.complete(), "{:?}", findings.reasons());
    assert!(findings.reasons().is_empty(), "{:?}", findings.reasons());
    assert_eq!(findings.with_findings(), vec!["test"]);
    for code in [1i32, 3i32] {
        let incomplete = collect(code, PhaseKind::Incomplete);
        assert!(!incomplete.complete());
        assert_eq!(incomplete.reasons(), vec!["test failed".to_owned()]);
        assert!(
            incomplete.with_findings().is_empty(),
            "{:?}",
            incomplete.with_findings()
        );
    }
}

#[test]
fn affected_checks_plan_a_phase_only_for_each_non_empty_test_list() {
    let harness = Harness::new("umbrella-test-phase-list");
    let mut inv = umbrella_invocation(&harness, &["check", "--output=text"]);
    let quality: Vec<&str> = UMBRELLA_PHASES.iter().map(|phase| phase.name()).collect();
    let tests = vec!["//a:plain_test".to_owned()];
    let coverage = vec!["//a:x_test".to_owned()];
    for (plain, covered, extra) in [
        (Vec::new(), Vec::new(), Vec::new()),
        (tests.clone(), Vec::new(), vec!["test"]),
        (Vec::new(), coverage.clone(), vec!["coverage"]),
        (tests, coverage, vec!["test", "coverage"]),
    ] {
        inv.affected_handoff = Some(AffectedHandoff {
            coverage_tests: covered,
            tests: plain,
            ..Default::default()
        });
        let request = inv.umbrella_request().expect("umbrella");
        let run = Run::new(&request);
        let labels: Vec<&str> = run.phases.iter().map(|&(_, label)| label).collect();
        let mut want = quality.clone();
        want.extend(extra);
        assert_eq!(labels, want);
        for (phase, invocation) in test_phases(&request) {
            assert_eq!(invocation.command, phase);
        }
    }
}

fn run_test_phase(harness: &Harness) -> (i32, PhaseKind) {
    let inv = umbrella_invocation(harness, &["test", "--output=text"]);
    let runner = harness.runner();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let run = execute_test_phase(&inv, harness.env(&runner, &mut out, &mut err));
    assert_eq!(run.effects, PhaseEffects::default());
    (run.code, run.kind)
}

#[test]
fn phase_reads_dx_test_completeness() {
    const FAILING_XML: &str = r#"<testsuites><testsuite name="s"><testcase name="fails" classname="c"><failure message="boom"/></testcase></testsuite></testsuites>"#;
    let failed_line = |uri: String| {
        test_result_full_line(&TestResultArgs {
            label: "//a:t",
            run: 1,
            shard: 1,
            attempt: 1,
            status: "FAILED",
            configuration: None,
            cached: None,
            duration_millis: None,
            entries: &[(String::from("test.xml"), uri)],
        })
    };
    let harness = Harness::new("umbrella-test-phase-findings");
    let uri = write_bep_artifact(&harness, "test.xml", FAILING_XML.as_bytes());
    let harness_9 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![failed_line(uri)]),
        ..harness
    };
    assert_eq!(run_test_phase(&harness_9), (3i32, PhaseKind::Findings));

    let harness_8 = Harness::new("umbrella-test-phase-missing");
    let missing = format!("file://{}", harness_8.temp.join("absent.xml").display());
    let harness_7 = Harness {
        bazel_code: 3,
        raw_bep: Some(vec![failed_line(missing)]),
        ..harness_8
    };
    assert_eq!(run_test_phase(&harness_7), (3i32, PhaseKind::Incomplete));

    let harness_6 = Harness {
        bazel_code: 1,
        ..Harness::new("umbrella-test-phase-build-failed")
    };
    assert_eq!(run_test_phase(&harness_6), (1i32, PhaseKind::Incomplete));
}

#[test]
fn phase_reports_launch_failure_as_host() {
    let harness = Harness {
        io_error: true,
        ..Harness::new("umbrella-test-phase-launch")
    };
    assert_eq!(run_test_phase(&harness), (1i32, PhaseKind::Host));

    let harness_5 = Harness {
        signalled: true,
        ..Harness::new("umbrella-test-phase-signalled")
    };
    assert_eq!(run_test_phase(&harness_5), (1i32, PhaseKind::Host));

    let harness_4 = Harness {
        bazel_code: 1,
        ..Harness::new("umbrella-test-phase-launch-build-failed")
    };
    assert_eq!(run_test_phase(&harness_4), (1i32, PhaseKind::Incomplete));
}

#[test]
fn phase_reports_full_disk_as_host() {
    let harness = Harness {
        bazel_code: 36,
        free_disk_bytes: Some(1 << 20i32),
        ..Harness::new("umbrella-test-phase-disk-full")
    };
    assert_eq!(run_test_phase(&harness), (36i32, PhaseKind::Host));
}

#[test]
fn phase_kind_stops_on_selection_host_cancel_or_failed_generate() {
    for kind in [
        PhaseKind::Clean,
        PhaseKind::Findings,
        PhaseKind::NonConvergence,
        PhaseKind::Tool,
        PhaseKind::Incomplete,
        PhaseKind::Report,
    ] {
        assert!(kind.continues(false), "{kind:?}");
        assert!(kind.continues(true), "{kind:?}");
        assert!(!kind.stop_reason().is_empty(), "expected non-empty");
    }
    for kind in [
        PhaseKind::Selection,
        PhaseKind::Host,
        PhaseKind::Cancelled,
        PhaseKind::GenerateFailed,
    ] {
        assert!(!kind.continues(false), "{kind:?}");
        assert!(!kind.continues(true), "{kind:?}");
        assert!(!kind.stop_reason().is_empty(), "expected non-empty");
    }
    assert!(PhaseKind::Compile.continues(false));
    assert!(!PhaseKind::Compile.continues(true));
    assert_eq!(PhaseKind::Compile.stop_reason(), "failed to compile");
}
