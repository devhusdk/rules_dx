use super::{
    BuildFiles, Collected, Unstable, collect_results, fold_diagnostics, map_diagnostic,
    map_severity, stage_artifact, stage_result,
};
use crate::quality_apply;
use alloc::collections::BTreeSet;
use dx_exec_core::common::{apply_to_bytes, read_output_events};
use dx_exec_quality_testing::{LAST_EVENT, QualityWorkspace, diagnostic, result_full};
use dx_output::{DiagnosticEvent, Origin, Severity, Snapshot};
use quality_result::decode_validated;
use quality_result::{encode_validated, proto};
use std::fs;
use std::path::Path;

const ASPECT: &str = "//core/quality:families/core.bzl%real_lint_aspect";

const TWO_DEPS: &str = "rust_library(\n    name = \"one\",\n    deps = [\"//a:a\"],\n)\n\nrust_library(\n    name = \"two\",\n    deps = [\"//b:b\"],\n)\n";

fn here() -> BuildFiles<'static> {
    BuildFiles::new(Path::new("."))
}

#[test]
fn severity_mapping_covers_all_arms() {
    assert!(map_severity(proto::Severity::Unspecified as i32).is_none());
    assert!(matches!(
        map_severity(proto::Severity::Info as i32),
        Some(Severity::Info)
    ));
    assert!(matches!(
        map_severity(proto::Severity::Warning as i32),
        Some(Severity::Warning)
    ));
    assert!(matches!(
        map_severity(proto::Severity::Error as i32),
        Some(Severity::Error)
    ));
    assert!(map_severity(99).is_none());
}

#[test]
fn diagnostic_mapping_rejects_bad_shapes() {
    let base = diagnostic("m", false);
    let mut partial = base.clone();
    partial.end_byte = None;
    assert!(map_diagnostic(&partial, Snapshot::Initial, &mut here()).is_none());
    let mut pathless = base;
    pathless.path = String::new();
    assert!(map_diagnostic(&pathless, Snapshot::Initial, &mut here()).is_none());
    assert!(map_diagnostic(&pathless, Snapshot::Terminal, &mut here()).is_none());
    let mut stripped = pathless;
    stripped.start_byte = None;
    stripped.end_byte = None;
    assert!(map_diagnostic(&stripped, Snapshot::Terminal, &mut here()).is_some());
}

fn finding(path: &str, start: u64, target: &str) -> DiagnosticEvent {
    DiagnosticEvent {
        path: Some(path.to_owned()),
        range: Some((start, start + 1)),
        origins: vec![Origin {
            configuration: None,
            producer: target.to_owned(),
            target: target.to_owned(),
        }],
        ..DiagnosticEvent::new(Severity::Warning, "ruff", "m")
    }
}

#[test]
fn folding_merges_each_held_finding_at_most_once() {
    let mut held = vec![finding("a.py", 0, "//:x"), finding("b.py", 4, "//:x")];
    fold_diagnostics(
        &mut held,
        vec![
            finding("b.py", 4, "//:y"),
            finding("b.py", 4, "//:z"),
            finding("c.py", 0, "//:y"),
        ],
    );
    let placed: Vec<(Option<&str>, Vec<&str>)> = held
        .iter()
        .map(|event| {
            let targets = event.origins.iter().map(|origin| origin.target.as_str());
            (event.path.as_deref(), targets.collect())
        })
        .collect();
    assert_eq!(
        placed,
        [
            (Some("a.py"), vec!["//:x"]),
            (Some("b.py"), vec!["//:x", "//:y"]),
            (Some("b.py"), vec!["//:z"]),
            (Some("c.py"), vec!["//:y"]),
        ]
    );
}

#[test]
fn unused_dependency_is_placed_on_its_build_line() {
    let root = dx_test_scratch::tempdir("dx-exec-quality-");
    fs::create_dir_all(root.path().join("p")).expect("package");
    let build = "rust_library(\n    name = \"lib\",\n    deps = [\"//a:a\"],\n)\n";
    fs::write(root.path().join("p/BUILD.bazel"), build).expect("build");
    let mut diagnostic = diagnostic("unused", false);
    diagnostic.path = String::new();
    diagnostic.start_byte = None;
    diagnostic.end_byte = None;
    diagnostic.build_dep = Some(proto::BuildDep {
        package: "p".to_owned(),
        target: "lib".to_owned(),
        label: "@@//a:a".to_owned(),
        ..Default::default()
    });
    let mut files = BuildFiles::new(root.path());
    let placed = map_diagnostic(&diagnostic, Snapshot::Terminal, &mut files).expect("mapped");
    let (start, end) = placed.range.expect("range");
    assert_eq!(placed.path.as_deref(), Some("p/BUILD.bazel"));
    assert_eq!(
        build.get(usize::try_from(start).expect("start")..usize::try_from(end).expect("end")),
        Some("\"//a:a\"")
    );

    fs::remove_file(root.path().join("p/BUILD.bazel")).expect("remove");
    let again = map_diagnostic(&diagnostic, Snapshot::Initial, &mut files).expect("mapped");
    assert_eq!(
        (again.path, again.range),
        (placed.path, placed.range),
        "one collection reads each BUILD file once"
    );
    let fresh = &mut BuildFiles::new(root.path());
    let kept = map_diagnostic(&diagnostic, Snapshot::Terminal, fresh).expect("mapped");
    assert!(kept.path.is_none() && kept.range.is_none());
}

#[test]
fn staging_rejects_results_the_report_cannot_carry() {
    let harness = QualityWorkspace::new("stage-reject");
    harness.write_source("src/a.py", "x = 1\n");
    let bytes = harness.valid_result(
        vec![diagnostic("unused", false)],
        vec![harness.replacement(b"y")],
    );
    let mut result = decode_validated(&bytes).expect("valid result");
    result.terminal_diagnostics = result.initial_diagnostics.clone();
    assert!(
        stage_artifact(&bytes, &mut here()).is_some(),
        "a valid artifact stages"
    );
    assert!(
        stage_result(&result, &mut here()).is_some(),
        "a valid result stages"
    );
    assert!(stage_artifact(b"not-a-validated-result", &mut here()).is_none());

    let mut short_snapshot = result.clone();
    let _unused2 = short_snapshot.terminal_snapshot[0].digest.pop();
    let mut no_severity = result.clone();
    no_severity.initial_diagnostics[0].severity = proto::Severity::Unspecified as i32;
    let mut no_end = result.clone();
    no_end.terminal_diagnostics[0].end_byte = None;
    let mut short_original = result;
    let _unused3 = short_original.replacements[0].original_digest.pop();
    for broken in [short_snapshot, no_severity, no_end, short_original] {
        assert!(stage_result(&broken, &mut here()).is_none());
        assert!(
            encode_validated(&broken).is_err(),
            "a producer cannot send what staging rejects"
        );
    }
}

#[test]
fn staging_rejects_non_utf8_replacements() {
    let harness = QualityWorkspace::new("stage-bytes");
    harness.write_source("src/a.py", "x = 1\n");
    let bytes = harness.valid_result(vec![], vec![harness.replacement(b"y")]);
    let mut result = decode_validated(&bytes).expect("valid result");
    result.replacements[0].edits[0].replacement = vec![0xFF];
    assert!(
        stage_result(&result, &mut here()).is_none(),
        "a change whose replacement is not text never reaches the report"
    );
    assert!(
        encode_validated(&result).is_err(),
        "a producer cannot send what staging rejects"
    );
}

#[test]
fn unstable_description_names_target_configuration_and_cause() {
    let mut item = Unstable {
        label: "//a:one".to_owned(),
        configuration: Some("cfg1".to_owned()),
        producer: "@@//a:one".to_owned(),
        convergence: "ITERATION_LIMIT",
        rounds: 10,
        tools: vec!["biome".to_owned(), "prettier".to_owned()],
    };
    let described = item.describe();
    for part in ["//a:one", "cfg1", "ITERATION_LIMIT", "biome", "prettier"] {
        assert!(described.contains(part), "{part}: {described}");
    }
    item.producer = "//b:other".to_owned();
    item.configuration = None;
    let after_edit = item.describe();
    assert!(after_edit.contains("//b:other"), "{after_edit}");
    assert!(!after_edit.contains("cfg1"), "{after_edit}");
}

#[test]
fn invalid_output_group_rejected() {
    let dir = dx_test_scratch::tempdir("dx-exec-quality-test-group-tmp-");
    let bep = dir.path().join("empty.bin");
    fs::write(&bep, "").expect("bep");
    let Err(error) = collect_results(
        &events(&bep),
        &dx_bep::Foreign::default(),
        "",
        dir.path(),
        &|| None,
    ) else {
        panic!("empty output group must fail"); // LCOV_EXCL_LINE - reason: defensive branch, issue: 1055
    };
    assert!(error.message().contains("invalid BEP config"));
}

fn events(bep: &Path) -> dx_bep::OutputEvents {
    read_output_events(bep).expect("events")
}

fn completion_id(label: &str) -> serde_json::Value {
    serde_json::json!({"targetCompleted": {
        "label": label,
        "aspect": ASPECT,
        "configuration": {"id": "cfg1"},
    }})
}

fn configured(labels: &[&str]) -> String {
    let children: Vec<serde_json::Value> =
        labels.iter().map(|label| completion_id(label)).collect();
    serde_json::json!({
        "id": {"targetConfigured": {"label": labels[0], "aspect": ASPECT}},
        "children": children,
    })
    .to_string()
}

fn produced(harness: &QualityWorkspace, label: &str, set: &str) -> Vec<String> {
    let artifact = harness.temp().join(format!("{set}.pb"));
    fs::write(&artifact, harness.valid_result(vec![], vec![])).expect("artifact");
    vec![
        serde_json::json!({
            "id": {"namedSet": {"id": set}},
            "namedSetOfFiles": {"files": [{"uri": format!("file://{}", artifact.display())}]},
        })
        .to_string(),
        serde_json::json!({
            "id": completion_id(label),
            "completed": {
                "success": true,
                "outputGroup": [{"name": "dx_results", "fileSets": [{"id": set}]}],
            },
        })
        .to_string(),
    ]
}

fn encode(lines: &[String]) -> Vec<u8> {
    dx_bep_testing::encode_stream(&lines.join("\n")).expect("encode")
}

fn collect(harness: &QualityWorkspace, lines: &[String]) -> Collected {
    collect_bytes(harness, &encode(lines))
}

fn collect_bytes(harness: &QualityWorkspace, bytes: &[u8]) -> Collected {
    let bep = harness.temp().join("events.bin");
    fs::write(&bep, bytes).expect("bep");
    collect_results(
        &events(&bep),
        &dx_bep::Foreign::default(),
        "dx_results",
        harness.workspace(),
        &|| None,
    )
    .expect("collected")
}

#[test]
fn failed_targets_keep_their_findings_and_stay_incomplete() {
    let target = |label: &str, success: bool, incomplete: bool, sets: &[&str]| {
        let groups = if sets.is_empty() {
            serde_json::json!([])
        } else {
            let refs: Vec<_> = sets
                .iter()
                .map(|set| serde_json::json!({"id": set}))
                .collect();
            serde_json::json!([{
                "name": "dx_results",
                "incomplete": incomplete,
                "fileSets": refs,
            }])
        };
        let done = |id: serde_json::Value| {
            serde_json::json!({
                "id": id,
                "completed": {"success": success, "outputGroup": groups},
            })
            .to_string()
        };
        let aspect = done(completion_id(label));
        let mut rule = completion_id(label);
        drop(
            rule["targetCompleted"]
                .as_object_mut()
                .and_then(|id| id.remove("aspect")),
        );
        [aspect, done(rule)]
    };
    let cases = [
        (
            "the target itself fails",
            target("//a:top", false, false, &["top"]),
            target("//a:dep", true, false, &["dep"]),
            vec!["in dep", "in top"],
            vec!["//a:dep", "//a:top"],
            false,
        ),
        (
            "a dependency fails",
            target("//a:top", false, false, &["top"]),
            target("//a:dep", false, false, &["dep"]),
            vec!["in dep", "in top"],
            vec!["//a:dep", "//a:top"],
            false,
        ),
        (
            "the group is incomplete",
            target("//a:top", false, true, &["top"]),
            target("//a:dep", true, false, &["dep"]),
            vec!["in dep", "in top"],
            vec!["//a:dep", "//a:top"],
            true,
        ),
        (
            "a file is missing",
            target("//a:top", false, false, &["top", "gone"]),
            target("//a:dep", true, false, &["dep"]),
            vec!["in dep", "in top"],
            vec!["//a:dep", "//a:top"],
            true,
        ),
        (
            "every file is missing",
            target("//a:top", false, false, &["gone"]),
            target("//a:dep", true, false, &["dep"]),
            vec!["in dep"],
            vec!["//a:dep"],
            true,
        ),
        (
            "the group is not listed",
            target("//a:top", false, false, &[]),
            target("//a:dep", true, false, &["dep"]),
            vec!["in dep"],
            vec!["//a:dep"],
            false,
        ),
    ];
    for (case, top, dep, findings, reported, named) in cases {
        for kind in 0..2 {
            let harness = QualityWorkspace::new("failed-targets");
            harness.write_source("src/a.py", "x = 1\n");
            let mut lines: Vec<String> = ["top", "dep", "gone"]
                .iter()
                .map(|set| {
                    let artifact = harness.temp().join(format!("{set}.pb"));
                    if *set != "gone" {
                        let found = vec![diagnostic(&format!("in {set}"), false)];
                        fs::write(&artifact, harness.valid_result(found, vec![]))
                            .expect("artifact");
                    }
                    serde_json::json!({
                        "id": {"namedSet": {"id": set}},
                        "namedSetOfFiles": {
                            "files": [{"uri": format!("file://{}", artifact.display())}],
                        },
                    })
                    .to_string()
                })
                .collect();
            lines.extend([top[kind].clone(), dep[kind].clone(), LAST_EVENT.to_owned()]);
            let collected = collect(&harness, &lines);
            assert!(!collected.complete, "{case}");
            assert!(collected.quiet.is_empty(), "{case}: {:?}", collected.quiet);
            let messages: BTreeSet<&str> = collected
                .initial
                .iter()
                .map(|event| event.message.as_str())
                .collect();
            assert_eq!(messages, BTreeSet::from_iter(findings.clone()), "{case}");
            let targets: BTreeSet<&str> = collected.targets.iter().map(String::as_str).collect();
            assert_eq!(targets, BTreeSet::from_iter(reported.clone()), "{case}");
            assert_eq!(
                collected
                    .problems
                    .iter()
                    .any(|problem| problem.contains("//a:top") && problem.contains("incomplete")),
                named,
                "{case}: {:?}",
                collected.problems
            );
        }
    }
}

#[test]
fn two_producers_both_reported_are_complete() {
    let harness = QualityWorkspace::new("producers-both");
    harness.write_source("src/a.py", "x = 1\n");
    let mut lines = vec![configured(&["//a:one", "//a:two"])];
    lines.extend(produced(&harness, "//a:one", "0"));
    lines.extend(produced(&harness, "//a:two", "1"));
    lines.push(LAST_EVENT.to_owned());
    let collected = collect(&harness, &lines);
    assert!(collected.complete, "{:?}", collected.problems);
    assert!(collected.problem_detail().is_none());
    assert_eq!(collected.targets.len(), 2);
}

#[test]
fn an_announced_producer_that_never_reports_is_incomplete() {
    let harness = QualityWorkspace::new("producers-one-missing");
    harness.write_source("src/a.py", "x = 1\n");
    let mut lines = vec![configured(&["//a:one", "//a:two"])];
    lines.extend(produced(&harness, "//a:one", "0"));
    lines.push(LAST_EVENT.to_owned());
    let collected = collect(&harness, &lines);
    assert!(!collected.complete);
    let detail = collected.problem_detail().expect("detail");
    assert!(detail.contains("//a:two"), "{detail}");
    assert!(detail.contains("never reported"), "{detail}");
}

#[test]
fn a_stream_without_bazels_last_event_is_incomplete() {
    let harness = QualityWorkspace::new("producers-unterminated");
    harness.write_source("src/a.py", "x = 1\n");
    let lines = produced(&harness, "//a:one", "0");
    let collected = collect(&harness, &lines);
    assert!(!collected.complete);
    assert_eq!(collected.problems.len(), 1, "{:?}", collected.problems);
    assert!(
        collected.problems[0].contains("last event"),
        "{:?}",
        collected.problems
    );
    let empty = collect(&harness, &[]);
    assert!(!empty.complete, "an empty stream proves nothing");
}

#[test]
fn no_applicable_work_is_complete_only_once_every_target_reported() {
    let harness = QualityWorkspace::new("producers-no-work");
    let done = serde_json::json!({
        "id": {"targetCompleted": {"label": "//a:docs", "configuration": {"id": "cfg1"}}},
        "completed": {"success": true},
    })
    .to_string();
    let announce = serde_json::json!({
        "id": {"targetConfigured": {"label": "//a:docs"}},
        "children": [{"targetCompleted": {"label": "//a:docs", "configuration": {"id": "cfg1"}}}],
    })
    .to_string();
    let clean = collect(&harness, &[announce.clone(), done, LAST_EVENT.to_owned()]);
    assert!(clean.complete, "{:?}", clean.problems);
    assert!(clean.tools.is_empty(), "{:?}", clean.tools);
    assert_eq!(clean.targets.len(), 0);
    assert_eq!(clean.quiet, BTreeSet::from(["//a:docs".to_owned()]));
    let missing = collect(&harness, &[announce, LAST_EVENT.to_owned()]);
    assert!(!missing.complete);
}

#[test]
fn skipped_targets_are_not_missing_results() {
    let harness = QualityWorkspace::new("producers-skipped");
    harness.write_source("src/a.py", "x = 1\n");
    let mut lines = vec![configured(&["//a:one", "//a:windows_only"])];
    lines.extend(produced(&harness, "//a:one", "0"));
    lines.push(
        serde_json::json!({"id": completion_id("//a:windows_only"), "aborted": {"reason": "SKIPPED"}})
            .to_string(),
    );
    lines.push(LAST_EVENT.to_owned());
    let collected = collect(&harness, &lines);
    assert!(collected.complete, "{:?}", collected.problems);
}

#[test]
fn a_skipped_check_is_kept_under_its_owner_and_other_skips_are_not() {
    let harness = QualityWorkspace::new("producers-skipped-check");
    let skipped = |label: &str| {
        serde_json::json!({
            "id": {"targetCompleted": {"label": label, "configuration": {"id": "cfg1"}}},
            "aborted": {"reason": "SKIPPED"},
        })
        .to_string()
    };
    let bep = harness.temp().join("events.bin");
    let lines = [
        skipped("//a:x.lint"),
        skipped("//a:other"),
        skipped("//a:moved"),
        LAST_EVENT.to_owned(),
    ];
    fs::write(&bep, encode(&lines)).expect("bep");
    let mut foreign = dx_bep::Foreign::default();
    foreign
        .owners
        .extend(["//a:x", "//a:moved"].map(|owner| (format!("{owner}.lint"), owner.to_owned())));
    let collected = collect_results(
        &events(&bep),
        &foreign,
        "dx_results",
        harness.workspace(),
        &|| None,
    )
    .expect("collected");
    let labels = |gaps: &[(Option<String>, dx_bep::EventGap)]| -> Vec<String> {
        gaps.iter()
            .filter_map(|(_, gap)| gap.label.clone())
            .collect()
    };
    assert_eq!(labels(&collected.skipped), ["//a:x"]);
    assert_eq!(labels(&collected.unfit), ["//a:other", "//a:x"]);
}

#[test]
fn a_check_that_a_filter_left_out_is_kept_under_its_owner() {
    let harness = QualityWorkspace::new("producers-filtered");
    let expanded = |labels: &[&str]| {
        let children: Vec<serde_json::Value> = labels
            .iter()
            .map(|label| serde_json::json!({"targetConfigured": {"label": label}}))
            .collect();
        serde_json::json!({
            "id": {"pattern": {"pattern": ["//..."]}},
            "children": children,
            "expanded": {},
        })
        .to_string()
    };
    let unloaded = serde_json::json!({
        "id": {"pattern": {"pattern": ["//..."]}},
        "aborted": {"reason": "LOADING_FAILURE"},
    })
    .to_string();
    let foreign = dx_bep::Foreign {
        owners: ["cpu", "gpu"]
            .map(|name| (format!("//a:{name}.lint"), format!("//a:{name}")))
            .into(),
        ..dx_bep::Foreign::default()
    };
    for (case, event, filtered) in [
        (
            "-gpu",
            expanded(&["//a:cpu", "//a:cpu.lint"]),
            &["//a:gpu"][..],
        ),
        ("gpu", expanded(&["//a:gpu", "//a:gpu.lint"]), &["//a:cpu"]),
        (
            "-manual",
            expanded(&["//a:cpu", "//a:gpu"]),
            &["//a:cpu", "//a:gpu"],
        ),
        ("none", expanded(&["//a:cpu.lint", "//a:gpu.lint"]), &[]),
        ("unloaded", unloaded, &[]),
    ] {
        let bep = harness.temp().join("events.bin");
        fs::write(&bep, encode(&[event, LAST_EVENT.to_owned()])).expect("bep");
        let collected = collect_results(
            &events(&bep),
            &foreign,
            "dx_results",
            harness.workspace(),
            &|| None,
        )
        .expect("collected");
        let got: Vec<&str> = collected.filtered.iter().map(String::as_str).collect();
        assert_eq!(got, filtered, "{case}");
    }
}

#[test]
fn nobuild_targets_are_not_missing_results() {
    let harness = QualityWorkspace::new("producers-nobuild");
    let mut lines = vec![configured(&["//a:one"])];
    lines.push(
        serde_json::json!({"id": completion_id("//a:one"), "aborted": {"reason": "NO_BUILD"}})
            .to_string(),
    );
    lines.push(LAST_EVENT.to_owned());
    let collected = collect(&harness, &lines);
    assert!(collected.complete, "{:?}", collected.problems);
}

#[test]
fn aborted_and_incomplete_producers_name_their_cause() {
    let harness = QualityWorkspace::new("producers-aborted");
    harness.write_source("src/a.py", "x = 1\n");
    let mut lines = vec![configured(&["//a:one", "//a:two"])];
    lines.extend(produced(&harness, "//a:one", "0"));
    lines.push(
        serde_json::json!({"id": completion_id("//a:two"), "aborted": {"reason": "USER_INTERRUPTED"}})
            .to_string(),
    );
    lines.push(LAST_EVENT.to_owned());
    let collected = collect(&harness, &lines);
    assert!(!collected.complete);
    assert!(
        collected.problems[0].ends_with("was aborted: USER_INTERRUPTED"),
        "{:?}",
        collected.problems
    );

    let partial = serde_json::json!({
        "id": completion_id("//a:one"),
        "completed": {
            "success": true,
            "outputGroup": [{"name": "dx_results", "incomplete": true}],
        },
    })
    .to_string();
    let partial_collected = collect(&harness, &[partial, LAST_EVENT.to_owned()]);
    assert!(!partial_collected.complete);
    assert!(
        partial_collected
            .problems
            .iter()
            .any(|path_value| path_value.contains("//a:one") && path_value.contains("incomplete")),
        "{:?}",
        partial_collected.problems
    );
}

#[test]
fn an_invalid_result_names_its_producer() {
    let harness = QualityWorkspace::new("producers-invalid");
    let artifact = harness.temp().join("bad.pb");
    fs::write(&artifact, b"not a result").expect("artifact");
    let lines = vec![
        serde_json::json!({
            "id": {"namedSet": {"id": "0"}},
            "namedSetOfFiles": {"files": [{"uri": format!("file://{}", artifact.display())}]},
        })
        .to_string(),
        serde_json::json!({
            "id": completion_id("//a:one"),
            "completed": {
                "success": true,
                "outputGroup": [{"name": "dx_results", "fileSets": [{"id": "0"}]}],
            },
        })
        .to_string(),
        LAST_EVENT.to_owned(),
    ];
    let collected = collect(&harness, &lines);
    assert!(!collected.complete);
    assert!(
        collected
            .problems
            .iter()
            .any(|path_value| path_value.contains("//a:one") && path_value.contains("invalid")),
        "{:?}",
        collected.problems
    );
}

#[test]
fn a_cut_off_last_line_is_incomplete_not_invalid() {
    let harness = QualityWorkspace::new("producers-cut-off");
    harness.write_source("src/a.py", "x = 1\n");
    let mut bytes = encode(&produced(&harness, "//a:one", "0"));
    let mut cut = encode(&[LAST_EVENT.to_owned()]);
    let _cut = cut.pop();
    bytes.extend(cut);
    let collected = collect_bytes(&harness, &bytes);
    assert!(!collected.complete);
    assert!(
        collected.problems[0].starts_with("build events cut off at event 3: cut off after"),
        "{:?}",
        collected.problems
    );
    assert!(
        collected
            .problems
            .contains(&"build events ended before Bazel's last event".to_owned()),
        "{:?}",
        collected.problems
    );
    assert!(!collected.tools.is_empty(), "{:?}", collected.tools);
}

#[test]
fn an_artifact_reported_by_two_targets_is_read_once() {
    let harness = QualityWorkspace::new("producers-shared-artifact");
    harness.write_source("src/a.py", "x = 1\n");
    let artifact = harness.temp().join("shared.pb");
    let bytes = harness.valid_result(vec![diagnostic("unused", false)], vec![]);
    fs::write(&artifact, bytes).expect("artifact");
    let report = |label: &str| {
        serde_json::json!({
            "id": completion_id(label),
            "completed": {
                "success": true,
                "outputGroup": [{"name": "dx_results", "fileSets": [{"id": "0"}]}],
            },
        })
        .to_string()
    };
    let lines = vec![
        serde_json::json!({
            "id": {"namedSet": {"id": "0"}},
            "namedSetOfFiles": {"files": [{"uri": format!("file://{}", artifact.display())}]},
        })
        .to_string(),
        report("//a:x"),
        report("//a:x_test"),
        LAST_EVENT.to_owned(),
    ];
    let once = collect(&harness, &lines[..3]);
    let twice = collect(&harness, &lines);
    assert_eq!(once.initial.len(), twice.initial.len());
    assert!(!twice.initial.is_empty(), "expected non-empty");
}

#[test]
fn a_bad_line_mid_stream_is_reported_not_fatal() {
    let harness = QualityWorkspace::new("producers-mid-stream");
    let mut lines = produced(&harness, "//a:one", "0");
    lines.push(LAST_EVENT.to_owned());
    let mut bytes = dx_bep_testing::UNDECODABLE_FRAME.to_vec();
    bytes.extend(encode(&lines));
    let bep = harness.temp().join("events.bin");
    fs::write(&bep, bytes).expect("bep");
    let collected = collect_results(
        &events(&bep),
        &dx_bep::Foreign::default(),
        "dx_results",
        harness.workspace(),
        &|| None,
    )
    .expect("a garbled line must not fail the run");
    assert!(
        collected
            .problems
            .iter()
            .any(|path_value| path_value.contains("event 1: undecodable event")),
        "{:?}",
        collected.problems
    );
    assert!(!collected.tools.is_empty(), "{:?}", collected.tools);
}

fn unused(target: &str, label: &str) -> proto::Diagnostic {
    let mut diagnostic = diagnostic("unused", false);
    diagnostic.path = String::new();
    diagnostic.start_byte = None;
    diagnostic.end_byte = None;
    diagnostic.build_dep = Some(proto::BuildDep {
        package: "p".to_owned(),
        target: target.to_owned(),
        label: label.to_owned(),
        ..Default::default()
    });
    diagnostic
}

fn collect_artifacts(harness: &QualityWorkspace, artifacts: &[(&str, Vec<u8>)]) -> Collected {
    let mut lines = vec![configured(
        &artifacts
            .iter()
            .map(|(label, _)| *label)
            .collect::<Vec<_>>(),
    )];
    for (index, (label, bytes)) in artifacts.iter().enumerate() {
        let set = index.to_string();
        let artifact = harness.temp().join(format!("{set}.pb"));
        fs::write(&artifact, bytes).expect("artifact");
        lines.push(
            serde_json::json!({
                "id": {"namedSet": {"id": set}},
                "namedSetOfFiles": {"files": [{"uri": format!("file://{}", artifact.display())}]},
            })
            .to_string(),
        );
        lines.push(
            serde_json::json!({
                "id": completion_id(label),
                "completed": {
                    "success": true,
                    "outputGroup": [{"name": "dx_results", "fileSets": [{"id": set}]}],
                },
            })
            .to_string(),
        );
    }
    lines.push(LAST_EVENT.to_owned());
    collect(harness, &lines)
}

fn unused_deps_artifact(deps: &[(&str, &str)]) -> Vec<u8> {
    let found: Vec<proto::Diagnostic> = deps
        .iter()
        .map(|(item_value, dir_value)| unused(item_value, dir_value))
        .collect();
    result_full(found.clone(), found, vec![], vec![])
}

#[test]
fn a_file_reached_through_a_directory_link_is_fixed_once_under_its_real_path() {
    let harness = QualityWorkspace::new("directory-link");
    harness.write_source("common/shared.py", "BAD\n");
    harness.write_source("common/BUILD.bazel", TWO_DEPS);
    dx_os_sys_core::fs::link_dir(
        &harness.workspace().join("common"),
        &harness.workspace().join("alias"),
    )
    .expect("link");
    let through = |package: &str| {
        let path = format!("{package}/shared.py");
        let mut found = diagnostic("m", true);
        found.path.clone_from(&path);
        let mut dep = unused("one", "@@//a:a");
        if let Some(dep) = &mut dep.build_dep {
            package.clone_into(&mut dep.package);
        }
        result_full(
            vec![found, dep],
            vec![],
            vec![harness.replacement_in(&path, b"GOOD\n")],
            vec![],
        )
    };

    let collected = collect_artifacts(
        &harness,
        &[
            ("//alias:one", through("alias")),
            ("//common:one", through("common")),
        ],
    );

    assert!(collected.complete, "{:?}", collected.problems);
    let changed: Vec<&str> = collected
        .changes
        .iter()
        .map(|change| change.path.as_str())
        .collect();
    assert_eq!(changed, ["common/BUILD.bazel", "common/shared.py"]);
    let found: BTreeSet<Option<&str>> = collected
        .initial
        .iter()
        .map(|event| event.path.as_deref())
        .collect();
    assert_eq!(
        found,
        BTreeSet::from([Some("common/BUILD.bazel"), Some("common/shared.py")])
    );
    let outcome = quality_apply::apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        harness.workspace(),
        true,
        true,
        &collected.changes,
    );
    assert!(outcome.not_applied.is_empty(), "{:?}", outcome.not_applied);
}

#[test]
fn a_build_file_that_is_not_utf8_keeps_its_tags_and_says_why_it_is_not_fixed() {
    let harness = QualityWorkspace::new("unused-deps-latin1");
    fs::create_dir_all(harness.workspace().join("p")).expect("package");
    let write = |tags: &str| {
        let mut bytes = b"# caf\xe9\n".to_vec();
        bytes.extend(
            TWO_DEPS
                .replace("\"one\",", &format!("\"one\",{tags}"))
                .bytes(),
        );
        fs::write(harness.workspace().join("p/BUILD.bazel"), bytes).expect("build");
        let artifact = unused_deps_artifact(&[("one", "@@//a:a")]);
        collect_artifacts(&harness, &[("//p:one", artifact)])
    };
    let kept = write("\n    tags = [\"dx-keep\"],");
    assert!(kept.initial.is_empty() && kept.terminal.is_empty());
    assert!(kept.complete, "{:?}", kept.problems);

    let reported = write("");
    assert!(reported.changes.is_empty());
    assert!(reported.complete, "{:?}", reported.problems);
    let [finding] = reported.terminal.as_slice() else {
        panic!("{:?}", reported.terminal);
    };
    assert_eq!(finding.path.as_deref(), Some("p/BUILD.bazel"));
    assert_eq!(finding.range, None);
    let reason = finding.unfixable_reason.as_deref().unwrap_or_default();
    assert!(reason.contains("save it as UTF-8"), "{reason}");
}

#[test]
fn a_folder_named_like_a_build_file_is_not_the_build_file() {
    let harness = QualityWorkspace::new("unused-deps-folder");
    fs::create_dir_all(harness.workspace().join("p/BUILD.bazel")).expect("folder");
    harness.write_source("p/BUILD", TWO_DEPS);
    let artifact = unused_deps_artifact(&[("one", "@@//a:a")]);
    let collected = collect_artifacts(&harness, &[("//p:one", artifact)]);
    assert!(collected.complete, "{:?}", collected.problems);
    let changed: Vec<_> = collected
        .changes
        .iter()
        .map(|change| &change.path)
        .collect();
    assert_eq!(changed, ["p/BUILD"]);
}

#[cfg(unix)]
#[test]
fn a_build_file_it_cannot_read_leaves_the_run_incomplete() {
    let harness = QualityWorkspace::new("unused-deps-unreadable");
    let package = harness.workspace().join("p");
    fs::create_dir_all(&package).expect("package");
    std::os::unix::fs::symlink("BUILD.bazel", package.join("BUILD.bazel")).expect("loop");
    let artifact = unused_deps_artifact(&[("one", "@@//a:a"), ("two", "@@//b:b")]);
    let mut collected = collect_artifacts(&harness, &[("//p:one", artifact.clone())]);
    let named = |problems: &[String]| {
        let [problem] = problems else {
            panic!("{problems:?}");
        };
        assert!(
            problem.starts_with("cannot read p/BUILD.bazel: "),
            "{problem}"
        );
    };
    named(&collected.problems);
    assert!(!collected.complete);

    collected.problems.clear();
    collected.complete = true;
    collected.absorb_host_result(&artifact, "host", harness.workspace());
    named(&collected.problems);
    assert!(!collected.complete);
}

#[test]
fn an_invalid_host_result_makes_the_results_incomplete() {
    let harness = QualityWorkspace::new("host-result-invalid");
    let valid = unused_deps_artifact(&[]);
    let mut collected = collect_artifacts(&harness, &[("//p:one", valid)]);
    assert!(collected.complete);
    collected.absorb_host_result(b"not a quality result", "host", harness.workspace());
    assert_eq!(
        collected.problems,
        ["host reported an invalid quality result"]
    );
    assert!(!collected.complete);
}

#[test]
fn unused_deps_in_one_build_file_become_one_change() {
    let harness = QualityWorkspace::new("unused-deps-one");
    harness.write_source("p/BUILD.bazel", TWO_DEPS);
    let bytes = unused_deps_artifact(&[("one", "@@//a:a"), ("two", "@@//b:b"), ("one", "@@//a:a")]);
    let collected = collect_artifacts(&harness, &[("//p:one", bytes)]);
    assert!(collected.conflicts.is_empty());
    assert_eq!(collected.changes.len(), 1);
    let change = &collected.changes[0];
    assert_eq!(change.path, "p/BUILD.bazel");
    let after = apply_to_bytes(TWO_DEPS.as_bytes(), &change.edits).expect("applied");
    let after_text = String::from_utf8(after).expect("utf8");
    assert_eq!(
        after_text,
        TWO_DEPS
            .replace("[\"//a:a\"]", "[]")
            .replace("[\"//b:b\"]", "[]")
    );
    assert!(
        collected
            .terminal
            .iter()
            .all(|err| err.path.as_deref() != Some("p/BUILD.bazel"))
    );
    assert!(collected.initial.iter().all(|err| err.fixable));
}

fn missing(target: &str, label: &str) -> proto::Diagnostic {
    let mut diagnostic = unused(target, "");
    if let Some(dep) = diagnostic.build_dep.as_mut() {
        dep.missing = true;
        dep.label = label.to_owned();
    }
    diagnostic.message = format!("missing {label}");
    diagnostic
}

#[test]
fn missing_dep_is_added_while_the_only_entry_is_removed() {
    let harness = QualityWorkspace::new("missing-dep-swap");
    harness.write_source("p/BUILD.bazel", TWO_DEPS);
    let found = vec![
        unused("one", "@@//a:a"),
        missing("one", "@@//q:needed"),
        missing("two", "@@x//:y"),
    ];
    let bytes = result_full(found.clone(), found, vec![], vec![]);
    let collected = collect_artifacts(&harness, &[("//p:one", bytes)]);
    assert_eq!(collected.changes.len(), 1);
    let change = &collected.changes[0];
    let after = apply_to_bytes(TWO_DEPS.as_bytes(), &change.edits).expect("applied");
    let after_text = String::from_utf8(after).expect("utf8");
    assert_eq!(after_text, TWO_DEPS.replace("//a:a", "//q:needed"));
    let on_list = |event: &DiagnosticEvent| event.message.contains("@@x//:y");
    let external = collected
        .initial
        .iter()
        .find(|err| on_list(err))
        .expect("event");
    assert!(external.path.is_some() && !external.fixable);
    assert!(
        collected
            .initial
            .iter()
            .filter(|err| !on_list(err))
            .all(|err| err.fixable)
    );
}

#[test]
fn unused_dep_edit_composes_with_another_editor() {
    let harness = QualityWorkspace::new("unused-deps-conflict");
    harness.write_source("p/BUILD.bazel", TWO_DEPS);
    let digest = dx_digest::blake3(TWO_DEPS.as_bytes()).to_vec();
    let snapshot = proto::FileSnapshot {
        path: "p/BUILD.bazel".to_owned(),
        digest,
    };
    let editor = result_full(
        vec![],
        vec![],
        vec![harness.replacement_in("p/BUILD.bazel", b"X")],
        vec![snapshot],
    );
    let unused = unused_deps_artifact(&[("one", "@@//a:a")]);
    let collected = collect_artifacts(&harness, &[("//p:fmt", editor), ("//p:one", unused)]);
    assert!(collected.conflicts.is_empty());
    assert_eq!(collected.changes.len(), 1);
    let after = apply_to_bytes(TWO_DEPS.as_bytes(), &collected.changes[0].edits).expect("applied");
    let after_text = String::from_utf8(after).expect("utf8");
    assert_eq!(
        after_text,
        TWO_DEPS
            .replacen("rust_library", "Xust_library", 1)
            .replace("[\"//a:a\"]", "[]")
    );
}

#[test]
fn rewritten_build_file_makes_the_unused_dep_change_stale() {
    let harness = QualityWorkspace::new("unused-deps-stale");
    harness.write_source("p/BUILD.bazel", TWO_DEPS);
    let bytes = unused_deps_artifact(&[("one", "@@//a:a")]);
    let collected = collect_artifacts(&harness, &[("//p:one", bytes)]);
    harness.write_source("p/BUILD.bazel", "# changed\n");
    let outcome = quality_apply::apply_collected_changes(
        &dx_atomic_fs::write_user_file,
        harness.workspace(),
        true,
        true,
        &collected.changes,
    );
    assert_eq!(outcome.applied.get("p/BUILD.bazel"), Some(&false));
    assert_eq!(
        outcome.not_applied,
        vec![("p/BUILD.bazel".to_owned(), "stale_source")]
    );
}

#[test]
fn editor_and_observer_artifacts_of_one_target_do_not_conflict() {
    let harness = QualityWorkspace::new("one-target-two-artifacts");
    harness.write_source("src/App.vue", "ab\n");
    let original = dx_digest::blake3(b"ab\n").to_vec();
    let fixed = dx_digest::blake3(b"Xb\n").to_vec();
    let snapshot = |digest: &[u8]| proto::FileSnapshot {
        path: "src/App.vue".to_owned(),
        digest: digest.to_vec(),
    };
    let mut eslint = decode_validated(&result_full(
        vec![],
        vec![],
        vec![harness.replacement_in("src/App.vue", b"X")],
        vec![snapshot(&original)],
    ))
    .expect("eslint result");
    eslint.terminal_snapshot = vec![snapshot(&fixed)];
    let typos = result_full(vec![], vec![], vec![], vec![snapshot(&original)]);
    let mut lines = vec![configured(&["//vue:components"])];
    for (set, bytes) in [
        ("0", encode_validated(&eslint).expect("encode")),
        ("1", typos),
    ] {
        let artifact = harness.temp().join(format!("{set}.pb"));
        fs::write(&artifact, bytes).expect("artifact");
        lines.push(
            serde_json::json!({
                "id": {"namedSet": {"id": set}},
                "namedSetOfFiles": {"files": [{"uri": format!("file://{}", artifact.display())}]},
            })
            .to_string(),
        );
    }
    lines.push(
        serde_json::json!({
            "id": completion_id("//vue:components"),
            "completed": {
                "success": true,
                "outputGroup": [{"name": "dx_results", "fileSets": [{"id": "0"}, {"id": "1"}]}],
            },
        })
        .to_string(),
    );
    lines.push(LAST_EVENT.to_owned());
    let collected = collect(&harness, &lines);
    assert!(collected.conflicts.is_empty());
    assert_eq!(collected.changes.len(), 1);
    assert_eq!(collected.terminal_digests["src/App.vue"], fixed.as_slice());
}

#[test]
fn only_a_settled_formatter_that_finds_a_file_clean_conflicts_with_a_change() {
    use proto::{Capability, Convergence};

    let harness = QualityWorkspace::new("clean-in-one-target");
    harness.write_source("src/a.py", "ab\n");
    let snapshot = |text: &[u8]| proto::FileSnapshot {
        path: "src/a.py".to_owned(),
        digest: dx_digest::blake3(text).to_vec(),
    };
    for (capability, convergence, conflicts) in [
        (Capability::Format, Convergence::Stable, 1),
        (Capability::Format, Convergence::Oscillation, 0),
        (Capability::Lint, Convergence::Stable, 0),
    ] {
        let result = |replacements, terminal, ended: Convergence| {
            let bytes = result_full(vec![], vec![], replacements, vec![snapshot(b"ab\n")]);
            let mut decoded = decode_validated(&bytes).expect("result");
            decoded.capability = capability.into();
            decoded.convergence = ended.into();
            decoded.terminal_snapshot = vec![snapshot(terminal)];
            encode_validated(&decoded).expect("encode")
        };
        let change = harness.replacement_in("src/a.py", b"X");
        let collected = collect_artifacts(
            &harness,
            &[
                (
                    "//a:three",
                    result(vec![change], b"Xb\n", Convergence::Stable),
                ),
                ("//a:two", result(vec![], b"ab\n", convergence)),
            ],
        );
        assert_eq!(collected.conflicts.len(), conflicts);
        assert_eq!(collected.changes.len(), 1 - conflicts);
    }
}

#[test]
fn an_unused_dep_is_removed_by_its_label_when_two_deps_share_a_name() {
    let found = unused("one", "@@//b:util");
    let harness = QualityWorkspace::new("unused-deps-same-name");
    let build = "java_library(\n    name = \"one\",\n    deps = [\n        \"//a:util\",\n        \"//b:util\",\n    ],\n)\n";
    harness.write_source("p/BUILD.bazel", build);
    let bytes = result_full(vec![found.clone()], vec![found], vec![], vec![]);
    let collected = collect_artifacts(&harness, &[("//p:one", bytes)]);
    let after = apply_to_bytes(build.as_bytes(), &collected.changes[0].edits).expect("applied");
    assert_eq!(
        String::from_utf8(after).expect("utf8"),
        build.replace("        \"//b:util\",\n", "")
    );
}
