use crate::exec::test_support::{Harness, invocation};
use dx_plan::plan;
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
    let bep = harness.workspace.join("missing-bep.json");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let inv = invocation(&["build", "--timings", "--output=json"]);
    super::announce_profile(
        &inv,
        &harness.workspace,
        &mut out,
        &mut err,
        trace_text,
        Some(&bep),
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
        Some(&bep),
        None,
    )
    .expect("announce");
    let timing_text = String::from_utf8(timing_err).expect("utf8");
    assert!(
        timing_text.contains("dx: timings, wall time 2.0s"),
        "{timing_text}"
    );
}
