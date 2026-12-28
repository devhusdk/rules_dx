use super::test_support::{Harness, write_bep_artifact};
use dx_testing::cli;
use std::fs;

const HAND_MADE: &str = r#"{"schema":"dx-bench/v1","results":[{"name":"parse","unit":"ms","mean":1.5,"stddev":0.25,"iterations":50}]}"#;

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0i32..8i32 {
            crc = (crc >> 1i32) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = Vec::new();
    let mut central = Vec::new();
    for &(name, content) in entries {
        let crc = crc32(content);
        let size = u32::try_from(content.len()).unwrap_or(u32::MAX);
        let offset = u32::try_from(zip.len()).unwrap_or(u32::MAX);
        zip.extend(0x0403_4b50u32.to_le_bytes());
        zip.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        zip.extend(crc.to_le_bytes());
        zip.extend(size.to_le_bytes());
        zip.extend(size.to_le_bytes());
        zip.extend(u16::try_from(name.len()).unwrap_or(u16::MAX).to_le_bytes());
        zip.extend([0, 0]);
        zip.extend(name.as_bytes());
        zip.extend(content);
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend(crc.to_le_bytes());
        central.extend(size.to_le_bytes());
        central.extend(size.to_le_bytes());
        central.extend(u16::try_from(name.len()).unwrap_or(u16::MAX).to_le_bytes());
        central.extend([0; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let offset = u32::try_from(zip.len()).unwrap_or(u32::MAX);
    zip.extend(&central);
    zip.extend(0x0605_4b50u32.to_le_bytes());
    zip.extend([0, 0, 0, 0]);
    zip.extend(
        u16::try_from(entries.len())
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    zip.extend(
        u16::try_from(entries.len())
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    zip.extend((u32::try_from(central.len()).unwrap_or(u32::MAX)).to_le_bytes());
    zip.extend(offset.to_le_bytes());
    zip.extend([0, 0]);
    zip
}

fn zip_with(name: &str, content: &[u8]) -> Vec<u8> {
    zip_of(&[(name, content)])
}

fn bench_harness(name: &str, outputs: Option<Vec<u8>>) -> Harness {
    let harness = Harness::new(name);
    harness.query.script_stdout("//app:parse_bench\n");
    let files: Vec<(String, String)> = outputs
        .map(|bytes| {
            (
                "test.outputs__outputs.zip".to_owned(),
                write_bep_artifact(&harness, "outputs.zip", &bytes),
            )
        })
        .into_iter()
        .collect();
    let line = serde_json::json!({
        "id": {"testResult": {"label": "//app:parse_bench", "run": 1i32, "shard": 1i32, "attempt": 1i32}},
        "testResult": {
            "status": "PASSED",
            "testActionOutput": files
                .iter()
                .map(|file| serde_json::json!({"name": file.0, "uri": file.1}))
                .collect::<Vec<_>>(),
        },
    })
    .to_string();
    Harness {
        raw_bep: Some(vec![line]),
        ..harness
    }
}

#[test]
fn bench_prints_the_table_and_writes_last_json() {
    let harness = bench_harness(
        "bench-table",
        Some(zip_with("dx-bench.json", HAND_MADE.as_bytes())),
    );
    let (code, out, err) = harness.run(&["bench", "//..."]);
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("//app:parse_bench"), "{out}");
    let row: Vec<&str> = out
        .lines()
        .find(|line| line.starts_with("parse"))
        .expect("parse row")
        .split_whitespace()
        .collect();
    assert_eq!(row, ["parse", "1.5", "0.25", "ms"], "{out}");
    let expressions = harness.query.expressions.borrow();
    assert!(expressions[0].starts_with("attr(tags, "), "{expressions:?}");
    let argv = harness.build_argv.borrow();
    let bazel = argv
        .iter()
        .find(|argv| argv.contains(&"test".to_owned()))
        .expect("bazel test");
    for flag in [
        "--runs_per_test=1",
        "--local_test_jobs=1",
        "--test_env=DX_BENCH=1",
    ] {
        assert!(bazel.contains(&flag.to_owned()), "{flag} in {bazel:?}");
    }
    assert!(
        bazel
            .iter()
            .any(|arg| arg.starts_with("--test_env=DX_BENCH_HOST=")),
        "{bazel:?}"
    );
    assert!(
        !bazel.iter().any(|arg| arg.contains("cache_test_results")),
        "{bazel:?}"
    );
    assert!(bazel.contains(&"//app:parse_bench".to_owned()), "{bazel:?}");
    let last =
        fs::read_to_string(harness.workspace.join(".cache/dx/bench/last.json")).expect("last.json");
    let last_2: serde_json::Value = serde_json::from_str(&last).expect("json");
    assert_eq!(last_2["schema"], "dx-bench/v1");
    assert_eq!(last_2["targets"][0]["label"], "//app:parse_bench");
    assert_eq!(last_2["targets"][0]["results"][0]["mean"], 1.5f64);
}

#[test]
fn bench_builds_in_the_chosen_mode_and_offline() {
    let harness = bench_harness(
        "bench-release",
        Some(zip_with("dx-bench.json", HAND_MADE.as_bytes())),
    );
    let (code, _, err) = harness.run(&["bench", "--release", "--offline", "//..."]);
    assert_eq!(code, 0i32, "{err}");
    let argv = harness.build_argv.borrow();
    let bazel = argv
        .iter()
        .find(|argv| argv.contains(&"test".to_owned()))
        .expect("bazel test");
    for flag in ["--config=dx_build_release", "--repository_disable_download"] {
        assert!(bazel.contains(&flag.to_owned()), "{flag} in {bazel:?}");
    }
    assert!(
        !bazel.contains(&"--config=dx_build_dev".to_owned()),
        "{bazel:?}"
    );
}

#[test]
fn bench_reads_bytestream_test_outputs_through_info_roots() {
    let harness = Harness::new("bench-bytestream");
    harness.query.script_stdout("//app:parse_bench\n");
    let testlogs = harness.temp.join("testlogs");
    harness
        .query
        .script_info(&format!("bazel-testlogs: {}\n", testlogs.display()));
    let dir = testlogs
        .join("app")
        .join("parse_bench")
        .join("test.outputs");
    fs::create_dir_all(&dir).expect("testlogs dir");
    fs::write(
        dir.join("outputs.zip"),
        zip_with("dx-bench.json", HAND_MADE.as_bytes()),
    )
    .expect("outputs.zip");
    let line = serde_json::json!({
        "id": {"testResult": {"label": "//app:parse_bench", "run": 1i32, "shard": 1i32, "attempt": 1i32}},
        "testResult": {
            "status": "PASSED",
            "testActionOutput": [{
                "name": "test.outputs__outputs.zip",
                "uri": "bytestream://remote.buildbuddy.io/blobs/abc/10",
            }],
        },
    })
    .to_string();
    let harness_2 = Harness {
        raw_bep: Some(vec![line]),
        ..harness
    };
    let (code, out, err) = harness_2.run(&["bench"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("parse  1.5"), "{out}");
    assert!(
        harness_2
            .workspace
            .join(".cache/dx/bench/last.json")
            .exists()
    );
}

fn last_document(harness: &Harness) -> serde_json::Value {
    let last =
        fs::read_to_string(harness.workspace.join(".cache/dx/bench/last.json")).expect("last.json");
    serde_json::from_str(&last).expect("json")
}

#[test]
fn a_benchmark_without_the_dep_group_it_needs_is_reported_as_skipped() {
    let skipped = |label: &str, unmet: &str| {
        [
            serde_json::json!({
                "id": {"targetConfigured": {"label": label}},
                "configured": {"targetKind": "py_test rule", "testSize": "SMALL"},
            })
            .to_string(),
            serde_json::json!({
                "id": {"targetCompleted": {"label": label, "configuration": {"id": "c"}}},
                "aborted": {"reason": "SKIPPED", "description": format!(
                    "Target {label} build was skipped.\nDependency chain:\n    {label} (1a2b3c)\n    {unmet}"
                )},
            })
            .to_string(),
        ]
    };
    let harness = Harness {
        raw_bep: Some([
            skipped(
                "//app:parse_bench",
                "@@rules_dx++uv+pypi//pytest_benchmark:pytest_benchmark (1a2b3c)   <-- target platform (@@//:board) didn't satisfy constraint @@platforms//:incompatible",
            ),
            skipped(
                "//app:other_bench",
                "//app:lib (1a2b3c)   <-- target platform (@@//:board) didn't satisfy constraint @@platforms//os:windows",
            ),
        ].concat()),
        ..Harness::new("bench-skipped")
    };
    harness
        .query
        .script_stdout("//app:other_bench\n//app:parse_bench\n");
    let (code, _, err) = harness.run(&["bench", "//app/..."]);
    assert_eq!(code, 0i32, "{err}");
    for line in [
        "dx: skipped 1 target incompatible with this platform; dx status --all lists what it lacks\n",
        "dx: skipped 1 target whose dep_group lacks a package, such as pytest_benchmark for //app:parse_bench; dx generate --apply sets the dep_group\n",
    ] {
        assert!(err.contains(line), "{err}");
    }
    harness
        .query
        .script_stdout("//app:other_bench\n//app:parse_bench\n");
    let (_, out, _) = harness.run(&["bench", "//app/...", "--output=json"]);
    let events: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("event"))
        .filter(|event: &serde_json::Value| event["code"] == "targets_skipped")
        .collect();
    let groups: Vec<_> = events
        .iter()
        .map(|event| event["skipped"].clone())
        .collect();
    assert_eq!(
        groups,
        [
            serde_json::json!([{"labels": ["//app:other_bench"], "reason": "target platform (@@//:board) didn't satisfy constraint @@platforms//os:windows"}]),
            serde_json::json!([{"labels": ["//app:parse_bench"], "reason": "its dep_group lacks pytest_benchmark"}]),
        ],
        "{out}"
    );
}

#[test]
fn bench_json_streams_one_benchmark_event_per_target() {
    let harness = bench_harness(
        "bench-json",
        Some(zip_with("dx-bench.json", HAND_MADE.as_bytes())),
    );
    let (code, out, err) = harness.run(&["bench", "--output=json"]);
    assert_eq!(code, 0i32, "{err}");
    let events = cli::json_events(&out);
    assert_eq!(
        cli::event_kinds(&events),
        ["command_started", "benchmark", "command_finished"]
    );
    assert_eq!(events[1]["target"], "//app:parse_bench");
    assert_eq!(events[1]["results"][0]["name"], "parse");
    assert_eq!(events[1]["results"][0]["mean"], 1.5f64);
    assert_eq!(
        last_document(&harness)["targets"][0]["results"][0]["name"],
        "parse"
    );
}

#[test]
fn bench_json_reports_a_missing_result_file_as_an_error() {
    let harness = bench_harness("bench-json-missing", None);
    let (code, out, err) = harness.run(&["bench", "--output=json"]);
    assert_eq!(code, 1i32, "{err}");
    let events = cli::json_events(&out);
    assert_eq!(
        cli::event_kinds(&events),
        ["command_started", "error", "command_finished"]
    );
    assert_eq!(events[1]["code"], "bench_results");
    assert_eq!(events[2]["exit_code"], 1i32);
}

#[test]
fn bench_fails_when_a_passing_test_wrote_no_file() {
    let harness = bench_harness("bench-missing", None);
    let (code, _, err) = harness.run(&["bench"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("//app:parse_bench: dx-bench.json was not written"),
        "{err}"
    );
    assert_eq!(cli::next_steps(&err).len(), 1usize, "{err}");
}

fn doc(mean: f64) -> String {
    format!(
        r#"{{"schema":"dx-bench/v1","results":[{{"name":"parse","unit":"ms","mean":{mean},"stddev":0.1,"iterations":50}}]}}"#
    )
}

fn compare_run(name: &str, current: f64, baseline: f64, fail_on: &str) -> (i32, String, String) {
    let harness = bench_harness(
        name,
        Some(zip_with("dx-bench.json", doc(current).as_bytes())),
    );
    fs::write(harness.workspace.join("a.json"), doc(baseline)).expect("baseline");
    harness.run(&["bench", "--compare", "a.json", fail_on, "--output=json"])
}

#[test]
fn a_thirty_percent_slowdown_fails_at_twenty_and_passes_at_fifty() {
    let (code, out, err) = compare_run("bench-cmp-20", 13.0, 10.0, "--max-regression=20");
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("parse is 30.0% slower"), "{err}");
    assert_eq!(cli::next_steps(&err).len(), 1usize, "{err}");
    let events = cli::json_events(&out);
    assert_eq!(cli::event_codes(&events), ["bench_regression"]);
    let result = &cli::event(&events, "benchmark")["results"][0];
    assert_eq!(result["baseline"], 10.0f64);
    assert!((result["delta_pct"].as_f64().expect("delta") - 30.0).abs() < 1e-9f64);
    let (code_2, _, err_2) = compare_run("bench-cmp-50", 13.0, 10.0, "--max-regression=50");
    assert_eq!(code_2, 0i32, "{err_2}");
}

#[test]
fn a_change_inside_two_stddevs_is_not_a_regression() {
    let (code, _, err) = compare_run("bench-cmp-noise", 10.1, 10.0, "--max-regression=0");
    assert_eq!(code, 0i32, "{err}");
}

#[test]
fn a_failed_run_keeps_the_previous_results() {
    let written = zip_with("dx-bench.json", doc(13.0).as_bytes());
    for (name, outputs, bazel_code) in [
        ("bench-keep-bazel", Some(written), 1i32),
        ("bench-keep-results", None, 0i32),
    ] {
        let harness = Harness {
            bazel_code,
            ..bench_harness(name, outputs)
        };
        let last = harness.workspace.join(".cache/dx/bench/last.json");
        fs::create_dir_all(last.parent().expect("parent")).expect("bench dir");
        fs::write(&last, doc(10.0)).expect("previous");
        let (code, _, err) = harness.run(&["bench", "//..."]);
        assert_ne!(code, 0i32, "{err}");
        assert_eq!(fs::read_to_string(&last).expect("last.json"), doc(10.0));
    }
}

#[test]
fn max_regression_fails_when_no_result_has_a_baseline() {
    let other = doc(10.0).replace("parse", "renamed");
    let harness = bench_harness(
        "bench-cmp-none",
        Some(zip_with("dx-bench.json", doc(13.0).as_bytes())),
    );
    fs::write(harness.workspace.join("a.json"), other).expect("baseline");
    let (code, out, err) = harness.run(&[
        "bench",
        "--compare",
        "a.json",
        "--max-regression=20",
        "--output=json",
    ]);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("dx: no baseline for //app:parse_bench: parse"),
        "{err}"
    );
    assert_eq!(
        cli::event_codes(&cli::json_events(&out)),
        ["bench_compare"]
    );
}

#[test]
fn compare_adds_baseline_columns_to_the_table() {
    let harness = bench_harness(
        "bench-cmp-table",
        Some(zip_with("dx-bench.json", doc(13.0).as_bytes())),
    );
    fs::write(harness.workspace.join("a.json"), doc(10.0)).expect("baseline");
    let (code, out, err) = harness.run(&["bench", "--compare", "a.json"]);
    assert_eq!(code, 0i32, "{err}");
    assert!(out.contains("baseline  delta %"), "{out}");
    let row: Vec<&str> = out
        .lines()
        .find(|line| line.starts_with("parse"))
        .expect("parse row")
        .split_whitespace()
        .collect();
    assert!(row.contains(&"10") && row.contains(&"+30.0"), "{out}");
}

#[test]
fn an_offline_compare_takes_a_file_and_refuses_a_git_ref() {
    let harness = bench_harness(
        "bench-cmp-offline",
        Some(zip_with("dx-bench.json", doc(13.0).as_bytes())),
    );
    let (code, out, err) =
        harness.run(&["bench", "--compare", "main", "--offline", "--output=json"]);
    assert_eq!(code, 2i32, "{out}{err}");
    assert_eq!(
        cli::event_codes(&cli::json_events(&out)),
        ["invalid_arguments"]
    );
    assert!(
        err.contains("--compare \"main\"") && err.contains("--offline"),
        "{err}"
    );
    assert!(harness.build_argv.borrow().is_empty());

    fs::write(harness.workspace.join("a.json"), doc(10.0)).expect("baseline");
    let (code_2, out_2, err_2) = harness.run(&["bench", "--compare", "a.json", "--offline"]);
    assert_eq!(code_2, 0i32, "{err_2}");
    assert!(out_2.contains("+30.0"), "{out_2}");
}

#[test]
fn a_narrower_scope_without_benchmarks_is_no_tests() {
    let harness = Harness::new("bench-none");
    harness.write_source("app/BUILD.bazel", "");
    harness.query.script_stdout("");
    let (code, _, err) = harness.run(&["bench", "//app/..."]);
    assert_eq!(code, 4i32, "{err}");
    assert!(err.contains("no_tests"), "{err}");
    assert!(harness.build_argv.borrow().is_empty());
}

#[test]
fn a_workspace_without_benchmarks_passes_with_an_empty_document() {
    let harness = Harness::new("bench-none-workspace");
    harness.query.script_stdout("");
    let (code, out, err) = harness.run(&["bench", "--output=json"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!err.contains("no_tests"), "{err}");
    let events = cli::json_events(&out);
    assert_eq!(
        cli::event_kinds(&events),
        ["command_started", "notice", "command_finished"]
    );
    assert_eq!(events[1]["code"], "workspace_without_benchmarks");
    assert_eq!(
        last_document(&harness),
        serde_json::json!({"schema": "dx-bench/v1", "targets": []})
    );
    assert!(harness.build_argv.borrow().is_empty());
}
