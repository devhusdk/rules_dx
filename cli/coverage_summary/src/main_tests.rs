use super::*;

fn cli(temp: &Path, invocation_id: &str) -> Cli {
    let temp_text = temp.display().to_string();
    let summary = format!("{temp_text}/summary.md");
    Cli::try_parse_from([
        "coverage_summary",
        "--runner-temp",
        &temp_text,
        "--step-summary",
        &summary,
        "--platform",
        "linux_x86_64",
        "--invocation-id",
        invocation_id,
        "--sha",
        "abc123",
        "--server-url",
        "https://github.example",
        "--repository",
        "devhusdk/rules_dx",
        "--run-id",
        "1",
    ])
    .expect("parses")
}

#[test]
fn the_comment_is_written_and_appended_to_the_step_summary() {
    let scratch = dx_test_scratch::tempdir("coverage-summary");
    let temp = scratch.path();
    fs::create_dir_all(temp.join("dx-reports/coverage")).expect("reports dir");
    fs::create_dir_all(temp.join("dx-reports/test")).expect("profile dir");
    fs::write(temp.join("dx_coverage.rc"), "0\n").expect("rc");
    fs::write(
        temp.join("dx-reports/coverage/sources.json"),
        r#"{"status":"pass","minimum":null,"covered_lines":1,"eligible_lines":2,"cell":"c","errors":["m"]}"#,
    )
    .expect("report");
    fs::write(
        temp.join("dx-reports/test/profile-test.json"),
        r#"{"cache":{"actions":1,"hit_percent":100,"remote_hits":1,"disk_hits":0},"duration_micros":0,"critical_path_micros":0}"#,
    )
    .expect("profile");
    fs::write(temp.join("summary.md"), "before\n").expect("summary");
    let cli = cli(temp, "b");
    write(&cli).expect("writes");
    let body = fs::read_to_string(temp.join("coverage_comment.md")).expect("comment");
    assert_eq!(
        body.lines().next(),
        Some("<!-- dx-coverage-summary: coverage linux_x86_64 b -->")
    );
    assert!(body.contains("\u{2014} PASS\n"), "{body}");
    assert!(body.contains("```text\nm\n```"), "{body}");
    assert!(
        body.contains("test: 100% cache hits (remote 100%, disk 0%)"),
        "{body}"
    );
    assert!(
        body.contains("Changed-line gate: not run (`dx.settings` in MODULE.bazel sets no `coverage_min_changed_lines`"),
        "{body}"
    );
    let summary = fs::read_to_string(temp.join("summary.md")).expect("summary");
    assert_eq!(summary, format!("before\n{body}"));
}

#[test]
fn an_empty_runner_temp_renders_unknown_and_not_run() {
    let scratch = dx_test_scratch::tempdir("coverage-summary-empty");
    let cli = cli(scratch.path(), "");
    let body = render(&inputs(&cli).expect("inputs"));
    assert!(body.contains("Gate exit: unknown "), "{body}");
    assert!(body.contains("\u{2014} FAIL\n"), "{body}");
    assert!(!body.contains("```"), "{body}");
}

#[test]
fn every_required_flag_is_required() {
    let error = Cli::try_parse_from(["coverage_summary", "--platform", "x"]).unwrap_err();
    assert_eq!(
        error.kind(),
        clap::error::ErrorKind::MissingRequiredArgument
    );
}

#[test]
fn a_non_utf8_input_is_read_lossily_not_dropped() {
    let scratch = dx_test_scratch::tempdir("coverage-summary-lossy");
    let temp = scratch.path();
    fs::write(temp.join("dx_coverage.rc"), b"0\n\xff").expect("rc");
    let body = render(&inputs(&cli(temp, "")).expect("inputs"));
    assert!(!body.contains("Gate exit: unknown"), "{body}");
}

#[test]
fn an_input_that_cannot_be_read_is_an_error_that_names_it() {
    for name in [
        "dx_coverage.rc",
        "dx_changed_lines.txt",
        "dx-reports/coverage/sources.json",
        "dx-reports/test/profile-test.json",
    ] {
        let scratch = dx_test_scratch::tempdir("coverage-summary-unreadable");
        let path: PathBuf = scratch.path().join(name).components().collect();
        fs::create_dir_all(&path).expect("directory in the place of the file");
        let err = write(&cli(scratch.path(), "")).expect_err(name).to_string();
        assert!(err.contains(&path.display().to_string()), "{err}");
    }
}

#[test]
fn a_write_failure_names_the_path() {
    let scratch = dx_test_scratch::tempdir("coverage-summary-fail");
    let temp = scratch.path();
    let mut args = cli(temp, "");
    args.runner_temp = temp.join("file");
    fs::write(&args.runner_temp, "").expect("file");
    let err = write(&args).expect_err("fails").to_string();
    assert!(err.contains("coverage_comment.md"), "{err}");
}
