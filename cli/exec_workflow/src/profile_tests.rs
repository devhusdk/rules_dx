use crate::test_support::Harness;
use dx_cli_testing::invocation;
use dx_error::code::ErrorCode;
use dx_plan::plan;
use dx_testing::cli::{events_of_kind, json_events, next_steps, stderr_diagnostics};
use flate2::Compression;
use flate2::write::GzEncoder;
use std::fs;
use std::io::Write;
use std::process;

#[test]
fn profile_passes_the_trace_flag_and_reports_json_and_text() {
    let harness = Harness::new("build-profile");
    let dir = harness.workspace.join(".dx").join("local").join("timings");
    fs::create_dir_all(&dir).expect("dir");
    let id = plan::run_id(process::id(), 0, &harness.temp);
    let trace = dir.join(format!("{id}.json.gz"));
    let json =
        r#"{"traceEvents":[{"cat":"action processing","name":"slow","ts":0,"dur":2000000}]}"#;
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    Write::write_all(&mut gz, json.as_bytes()).expect("gzip");
    fs::write(&trace, gz.finish().expect("finish")).expect("trace");
    let inv = invocation(&["build", "--timings", "--output=json"]);
    let run = harness.probe_with(&inv, &[Some(0i32)]);
    let flag = format!("--profile={}", trace.display());
    assert!(run.argv[0].contains(&flag), "{:?}", run.argv);
    assert!(
        run.argv[0].contains(&"--experimental_collect_local_sandbox_action_metrics".to_owned()),
        "{:?}",
        run.argv
    );
    let notice = run
        .out
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("json"))
        .find(|event| event["code"] == "timings_report")
        .expect("notice");
    assert_eq!(
        notice["path"],
        dir.join("report.json").display().to_string()
    );
    assert!(
        notice["message"]
            .as_str()
            .expect("message")
            .contains("slow")
    );
    assert!(dir.join("report.json").is_file());
    let (code, _, err) = harness.run(&["build", "--timings"]);
    assert_eq!(code, 0i32);
    assert!(err.contains("dx: timings, wall time 2.0s"), "{err}");
    let untimed = harness.probe_with(&invocation(&["build"]), &[Some(0i32)]);
    assert!(
        !untimed.argv[0]
            .iter()
            .any(|arg| arg.starts_with("--profile"))
    );
}

#[test]
fn profile_reports_json_and_text_from_the_trace() {
    let harness = Harness::new("build-profile-report");
    let dir = harness.workspace.join(".dx").join("local").join("timings");
    fs::create_dir_all(&dir).expect("dir");
    let trace = dir.join("1.json.gz");
    let json =
        r#"{"traceEvents":[{"cat":"action processing","name":"slow","ts":0,"dur":2000000}]}"#;
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    Write::write_all(&mut gz, json.as_bytes()).expect("gzip");
    fs::write(&trace, gz.finish().expect("finish")).expect("trace");
    let trace_text = trace.to_str().expect("utf8");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let inv = invocation(&["build", "--timings", "--output=json"]);
    super::announce_profile(
        &inv,
        &harness.workspace,
        &mut out,
        &mut err,
        trace_text,
        None,
        None,
    )
    .expect("announce");
    let notice: serde_json::Value = serde_json::from_slice(&out).expect("json");
    assert_eq!(notice["code"], "timings_report");
    assert_eq!(
        notice["path"],
        dir.join("report.json").display().to_string()
    );
    assert!(
        notice["message"]
            .as_str()
            .expect("message")
            .contains("slow")
    );
    assert!(dir.join("report.json").is_file());
    let mut timing_err = Vec::new();
    let timing_inv = invocation(&["build", "--timings"]);
    super::announce_profile(
        &timing_inv,
        &harness.workspace,
        &mut Vec::new(),
        &mut timing_err,
        trace_text,
        None,
        None,
    )
    .expect("announce");
    let timing_text = String::from_utf8(timing_err).expect("utf8");
    assert!(
        timing_text.contains("dx: timings, wall time 2.0s"),
        "{timing_text}"
    );
}

#[test]
fn a_trace_directory_that_cannot_be_made_stops_before_bazel() {
    for words in [["build", "--timings"], ["run", "--timings"]] {
        let harness = Harness::new("timings-no-dir");
        harness.write_source(".dx/local/timings", "a file");
        let text = harness.probe_with(&invocation(&[words[0], words[1], "//app:bin"]), &[]);
        assert_ne!(text.code, 0i32);
        assert!(text.argv.is_empty(), "{:?}", text.argv);
        let codes: Vec<&str> = stderr_diagnostics(&text.err)
            .iter()
            .map(|found| found.0)
            .collect();
        assert_eq!(codes, ["timings_unavailable"], "{}", text.err);
        assert_eq!(
            next_steps(&text.err),
            [ErrorCode::TimingsUnavailable.step()],
            "{}",
            text.err
        );
        let json = harness.probe_with(
            &invocation(&[words[0], words[1], "--output=json", "//app:bin"]),
            &[],
        );
        assert_eq!(json.code, text.code);
        let events = json_events(&json.out);
        let errors = events_of_kind(&events, "error");
        assert_eq!(errors.len(), 1, "{}", json.out);
        assert_eq!(errors[0]["code"], "timings_unavailable");
    }
}
