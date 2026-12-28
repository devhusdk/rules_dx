use crate::{
    ActionCounts, BenchmarkEvent, BenchmarkResult, BuildFailureEvent, CapabilityEvent,
    ChangeEffect, ChangeEvent, ChangeKind, ChangedLineCoverageEvent, ConfigFileEvent,
    CoverageEvent, DiagnosticEvent, EVENTS, Edit, Excerpt, FailureDiagnostic, FailureFacts,
    FailureRelated, FamilyToolsEvent, FileWrite, FindingRecord, FindingsAcceptedEvent,
    FinishedCounts, GenerationDetail, LeftCount, MnemonicCpu, NoticeEvent, Origin, OwnedFileEvent,
    PackageRef, PhaseWall, PlanFindingEvent, Position, RelatedEvent, SCHEMA_MAJOR, SCHEMA_MINOR,
    ServerRss, Severity, SkippedTargets, SlotEvent, StatusEvent, SummaryEvent, TestCase,
    TestCounts, TestOutcome, benchmark_event, build_failure_event, capability_event, change_event,
    changed_line_coverage_event, command_finished, command_started, config_file_event,
    coverage_event, diagnostic_event, error_event, failure_event, family_tools_event,
    finding_value, findings_accepted_event, generation_error_event, init_plan_event,
    nest_phase_event, notice_event, notice_value, operation_event, owned_file_event, report_event,
    selection_event, skipped_event, slot_event, status_event, summary_event, test_outcome_event,
    with_correlation, written_value,
};
use dx_error::Location;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use jsonschema::draft202012;
use serde_json::{Value, json};

const SCHEMA: &str = include_str!("../schema/events.schema.json");
const DIGEST: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn schema() -> Value {
    serde_json::from_str(SCHEMA).expect("schema is JSON")
}

#[test]
fn schema_defines_exactly_the_registered_events() {
    let schema = schema();
    let defs = schema["$defs"].as_object().expect("$defs");
    let mut defined: Vec<&str> = defs
        .keys()
        .map(String::as_str)
        .filter(|name| !matches!(*name, "schema" | "finished" | "fix"))
        .collect();
    defined.sort_unstable();
    let mut registered = EVENTS.to_vec();
    registered.sort_unstable();
    assert_eq!(defined, registered);
}

#[test]
fn schema_pins_the_current_version() {
    let version = &schema()["$defs"]["schema"]["properties"];
    assert_eq!(version["major"]["const"], SCHEMA_MAJOR);
    assert_eq!(version["minor"]["const"], SCHEMA_MINOR);
}

fn started() -> Value {
    command_started("check", "default").expect("started")
}

fn finished() -> Value {
    let counts = FinishedCounts {
        actions: Some(ActionCounts::default()),
        bes_url: Some("https://app.example.com/i/abc".to_owned()),
        changes: Some([1, 2]),
        diagnostics: Some([1, 2, 3]),
        effects: Some([1, 0]),
        findings: None,
        phases: vec![
            PhaseWall::new("test".to_owned(), 1500, Some(ActionCounts::default())),
            PhaseWall::new("build".to_owned(), 900, None).with_build(
                Some(1200),
                Some(600),
                vec![MnemonicCpu {
                    cpu_ms: 400,
                    executed: 3,
                    mnemonic: "Rustc".to_owned(),
                }],
            ),
        ],
        results_complete: Some(true),
        run_id: Some("r1".to_owned()),
        tests: Some(TestCounts::default()),
    };
    command_finished(0, &counts)
}

fn diagnostic() -> DiagnosticEvent {
    let mut event = DiagnosticEvent::new(Severity::Warning, "tool", "message");
    event.path = Some("a.rs".to_owned());
    event.range = Some((1, 2));
    event
}

fn full_diagnostic() -> Value {
    let mut event = diagnostic();
    event.rule = Some("rule".to_owned());
    event.unfixable_reason = Some("why".to_owned());
    event.origins = vec![Origin {
        configuration: None,
        producer: "p".to_owned(),
        target: "//a:b".to_owned(),
    }];
    event.package = Some(PackageRef {
        fixed: Some(vec!["2".to_owned()]),
        license: Some("MIT".to_owned()),
        name: "n".to_owned(),
        version: "1".to_owned(),
    });
    event.related = vec![RelatedEvent {
        applicability: Some("safe".to_owned()),
        message: "m".to_owned(),
        path: Some("a.rs".to_owned()),
        range: Some((1, 2)),
        replacement: Some("x".to_owned()),
        role: "fix".to_owned(),
    }];
    let mut record = FindingRecord::single(event);
    record.span = Some((
        Position { column: 1, line: 1 },
        Position { column: 2, line: 1 },
    ));
    finding_value(&record)
}

fn benchmark(full: bool) -> BenchmarkEvent {
    BenchmarkEvent {
        results: vec![BenchmarkResult {
            baseline: full.then_some(1.5),
            delta_pct: full.then_some(-20.0),
            iterations: 10,
            mean: 1.2,
            name: "parse".to_owned(),
            stddev: 0.1,
            unit: "ns".to_owned(),
        }],
        target: "//a:bench".to_owned(),
    }
}

fn slot(full: bool) -> SlotEvent {
    SlotEvent {
        action: "add".to_owned(),
        base: full.then(|| "origin/main".to_owned()),
        branch: full.then(|| "b".to_owned()),
        disk_bytes: full.then_some(5),
        holder: full.then(|| "h".to_owned()),
        path: "/w".to_owned(),
        reason: full.then(|| "r".to_owned()),
        server: false,
        slot: full.then_some(1),
        state: "held".to_owned(),
    }
}

fn coverage(full: bool) -> CoverageEvent {
    CoverageEvent {
        cell: "c".to_owned(),
        collector: full.then(|| "bazel 8".to_owned()),
        covered_lines: 1,
        dirty: full,
        dx_version: "1".to_owned(),
        eligible_files: 1,
        eligible_lines: 2,
        errors: 0,
        excluded_files: 0,
        excluded_lines: 0,
        minimum: full.then_some(80),
        passed: true,
        raw_lines: 3,
        sha: full.then(|| "abc".to_owned()),
        support_files: 0,
        unsupported_files: 0,
    }
}

fn outcome(full: bool) -> TestOutcome {
    let mut built = TestOutcome {
        evidence_complete: true,
        outcome: "passed".to_owned(),
        target: "//a:t".to_owned(),
        ..TestOutcome::default()
    };
    if full {
        built.configuration = Some("c".to_owned());
        built.bazel_status = Some("PASSED".to_owned());
        built.cached = Some(true);
        built.run = Some(1);
        built.shard = Some(1);
        built.attempt = Some(1);
        built.superseded = true;
        built.duration_millis = Some(5);
        built.size = Some("small".to_owned());
        built.timeout_seconds = Some(60);
        built.cases_total = Some(2);
        built.cases_failed = Some(1);
        built.cases_error = Some(1);
        built.cases_skipped = Some(1);
        built.artifacts_missing = 1;
        built.artifacts_invalid = 1;
        built.cases_omitted = 1;
        built.evidence_complete = false;
        built.log_path = Some("l".to_owned());
        built.log_tail = Some("tail".to_owned());
        built.outputs_path = Some("o".to_owned());
        built.cases = vec![TestCase {
            classname: Some("C".to_owned()),
            file: Some("f.rs".to_owned()),
            line: Some(3),
            message: Some("m".to_owned()),
            name: "n".to_owned(),
            outcome: "failed".to_owned(),
        }];
    }
    built
}

fn failure(full: bool) -> BuildFailureEvent {
    let related = FailureRelated {
        applicability: Some("safe".to_owned()),
        column: Some(1),
        line: Some(1),
        message: "m".to_owned(),
        path: Some("a".to_owned()),
        replacement: Some("x".to_owned()),
        role: "r".to_owned(),
    };
    BuildFailureEvent {
        category: "compile".to_owned(),
        configuration: full.then(|| "c".to_owned()),
        count: if full { 2 } else { 1 },
        diagnostics: vec![FailureDiagnostic {
            code: full.then(|| "E1".to_owned()),
            column: full.then_some(1),
            line: full.then_some(1),
            message: "m".to_owned(),
            path: full.then(|| "a".to_owned()),
            related: if full { vec![related] } else { Vec::new() },
            severity: "error".to_owned(),
        }],
        diagnostics_status: "complete".to_owned(),
        diagnostics_total: 1,
        exit_code: full.then_some(1),
        message: full.then(|| "m".to_owned()),
        mnemonic: full.then(|| "Rustc".to_owned()),
        primary_output: full.then(|| "out".to_owned()),
        stage: "build".to_owned(),
        target: full.then(|| "//a:b".to_owned()),
        target_kind: "rust_library".to_owned(),
        targets: if full {
            vec!["//a:b".to_owned()]
        } else {
            Vec::new()
        },
        tool: full.then(|| "rustc".to_owned()),
    }
}

fn samples() -> Vec<Value> {
    let mut out = core_samples();
    out.extend(detail_samples());
    out.extend(tail_samples());
    out
}

fn core_samples() -> Vec<Value> {
    let capability = CapabilityEvent {
        availability: "available".to_owned(),
        detail: "d".to_owned(),
        effect: "e".to_owned(),
        flags: vec!["--x".to_owned()],
        name: "check".to_owned(),
        outputs: vec!["json".to_owned()],
        passthrough: false,
        reports: vec!["sarif".to_owned()],
        scope_policy: "p".to_owned(),
        source: "cli-grammar".to_owned(),
    };
    let change = ChangeEvent {
        edits: vec![Edit {
            end: 1,
            replacement: "x".to_owned(),
            start: 0,
        }],
        kind: ChangeKind::Modify,
        path: "a.txt".to_owned(),
        source_digest: Some(DIGEST.to_owned()),
    };
    let gate = ChangedLineCoverageEvent {
        base: "main".to_owned(),
        covered_lines: 1,
        dx_version: "1".to_owned(),
        eligible_lines: 2,
        merge_base: "abc".to_owned(),
        minimum: 80,
        result: "fail".to_owned(),
        uncovered: vec![("a.rs".to_owned(), 3)],
        uninstrumented: vec!["b.rs".to_owned()],
    };
    vec![
        benchmark_event(&benchmark(false)).expect("benchmark"),
        benchmark_event(&benchmark(true)).expect("benchmark"),
        build_failure_event(&failure(false)).expect("failure"),
        build_failure_event(&failure(true)).expect("failure"),
        capability_event(&capability).expect("capability"),
        change_event(&change, ChangeEffect::Applied, None, true).expect("change"),
        change_event(&change, ChangeEffect::Refused, Some("why"), false).expect("change"),
        written_value("a.txt", FileWrite::Delete),
        changed_line_coverage_event(&gate).expect("gate"),
        finished(),
        command_finished(1, &FinishedCounts::default()),
        started(),
        coverage_event(&coverage(false)).expect("coverage"),
        coverage_event(&coverage(true)).expect("coverage"),
        diagnostic_event(&diagnostic()).expect("diagnostic"),
        full_diagnostic(),
    ]
}

fn detail_samples() -> Vec<Value> {
    let facts = FailureFacts {
        cause: "exit",
        excerpt: Some(&Excerpt {
            text: "t".to_owned(),
            truncated: true,
        }),
        location: Some(&Location::new("a").with_line(Some(1))),
        next: Some("run it again"),
        status: Some(2i32),
    };
    vec![
        error_event(ErrorCode::BazelFailed, "m", None, None, None).expect("error"),
        error_event(
            ErrorCode::BazelFailed,
            "m",
            Some("a"),
            Some("--f"),
            Some("p"),
        )
        .expect("error"),
        generation_error_event(
            ErrorCode::GenerationFailed,
            "m",
            Some("a"),
            Some("p"),
            &GenerationDetail {
                fix: Some(("a/BUILD.bazel", "d")),
                import: Some("x"),
                kind: Some("unresolved_import"),
                language: "py",
            },
        )
        .expect("error"),
        failure_event(ErrorCode::BazelFailed, "m", Some("p"), &facts).expect("failure"),
    ]
}

fn tail_samples() -> Vec<Value> {
    let mut notice = NoticeEvent::info(NoticeCode::ToolSkipped, "message");
    notice.related_command = Some("check".to_owned());
    notice.scope = Some(vec!["//a".to_owned()]);
    notice.path = Some("a".to_owned());
    notice.language = Some("rust".to_owned());
    notice.import = Some("x".to_owned());
    notice.fix = Some(("a/BUILD.bazel".to_owned(), "d".to_owned()));
    notice.labels = Some(vec!["//a:b".to_owned()]);
    let skipped = SkippedTargets {
        labels: vec!["//a:b".to_owned()],
        reason: Some("why".to_owned()),
    };
    let plan = PlanFindingEvent {
        after: "a".to_owned(),
        before: "b".to_owned(),
        file: "f".to_owned(),
        hint: "h".to_owned(),
        kind: "k".to_owned(),
        line: 3,
        subject: "s".to_owned(),
    };
    let phase = |event: Value| nest_phase_event(event, "check", "lint", "c1").expect("nest");
    vec![
        init_plan_event(&plan).expect("plan"),
        notice_event(&NoticeEvent::warning(NoticeCode::ToolSkipped, "message")).expect("notice"),
        notice_value(&notice),
        skipped_event(&notice, &[skipped]).expect("skipped"),
        operation_event("check", "lint", None).expect("operation"),
        owned_file_event(&OwnedFileEvent {
            owns: "lines".to_owned(),
            path: ".gitignore".to_owned(),
            state: "current".to_owned(),
        })
        .expect("owned file"),
        operation_event("check", "lint", Some(&["//a".to_owned()])).expect("operation"),
        phase(started()),
        phase(finished()),
        report_event("sarif", "r.sarif", true).expect("report"),
        selection_event(DIGEST, DIGEST, DIGEST).expect("selection"),
        slot_event(&slot(false)).expect("slot"),
        slot_event(&slot(true)).expect("slot"),
        status_event(&StatusEvent {
            detail: "d".to_owned(),
            hint: "h".to_owned(),
            name: "n".to_owned(),
            severity: "info".to_owned(),
        })
        .expect("status"),
        summary_event(&SummaryEvent {
            cache_free_bytes: Some(1),
            disk_bytes: Some(1),
            disk_cache_bytes: Some(1),
            memory_available_bytes: Some(1),
            memory_total_bytes: Some(1),
            server_rss: vec![ServerRss {
                pid: 1,
                rss_bytes: 1,
                workspace: Some("/w".to_owned()),
            }],
            servers: 1,
            servers_rss_bytes: 1,
            slots: 1,
        }),
        test_outcome_event(&outcome(false)).expect("outcome"),
        test_outcome_event(&outcome(true)).expect("outcome"),
        config_file_event(&ConfigFileEvent {
            base: None,
            edited: None,
            file: "ruff.toml".to_owned(),
            patch: None,
            role: "root".to_owned(),
            tool: "ruff".to_owned(),
        })
        .expect("bound config file"),
        family_tools_event(&FamilyToolsEvent {
            capability: "lint".to_owned(),
            family: "python".to_owned(),
            tools: vec!["ruff".to_owned()],
        })
        .expect("family tools"),
        findings_accepted_event(&FindingsAcceptedEvent {
            accepted: 3,
            left: vec![LeftCount {
                count: 1,
                reason: "unformatted".to_owned(),
            }],
            tool: "ruff".to_owned(),
        })
        .expect("accepted findings"),
        config_file_event(&ConfigFileEvent {
            base: Some(".cache/dx/config/hlint/base.yaml".to_owned()),
            edited: Some(true),
            file: ".hlint.yaml".to_owned(),
            patch: Some("--- a/.hlint.yaml\n+++ b/.hlint.yaml\n".to_owned()),
            role: "root".to_owned(),
            tool: "hlint".to_owned(),
        })
        .expect("config file"),
        with_correlation(started(), "c1").expect("correlation"),
    ]
}

#[test]
fn every_event_sample_matches_the_schema() {
    let validator = draft202012::new(&schema()).expect("schema compiles");
    let mut seen = Vec::new();
    for sample in samples() {
        let name = sample["event"].as_str().expect("event").to_owned();
        let errors: Vec<String> = validator
            .iter_errors(&sample)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}\n{sample}");
        seen.push(name);
    }
    for name in EVENTS {
        assert!(
            seen.iter().any(|found| found == name),
            "no sample for {name}"
        );
    }
}

#[test]
fn an_unknown_field_fails_the_schema() {
    let validator = draft202012::new(&schema()).expect("schema compiles");
    let mut event = started();
    event["extra"] = json!(1u64);
    assert!(!validator.is_valid(&event));
}

#[test]
fn an_unknown_field_on_a_finished_event_fails_the_schema() {
    let validator = draft202012::new(&schema()).expect("schema compiles");
    let phase = nest_phase_event(finished(), "check", "resolve", "c1").expect("phase_finished");
    assert_eq!(phase["event"], "phase_finished");
    assert!(validator.is_valid(&phase), "{phase}");
    let mut extra = phase;
    extra["extra"] = json!(1u64);
    assert!(!validator.is_valid(&extra));
    let mut command = finished();
    command["extra"] = json!(1u64);
    assert!(!validator.is_valid(&command));
}

#[test]
fn command_finished_requires_a_status() {
    let validator = draft202012::new(&schema()).expect("schema compiles");
    let mut event = finished();
    assert_eq!(event["status"], "ok");
    assert!(validator.is_valid(&event));
    event["status"] = json!("done");
    assert!(!validator.is_valid(&event));
    let _unused1 = event.as_object_mut().expect("object").remove("status");
    assert!(!validator.is_valid(&event));
}
