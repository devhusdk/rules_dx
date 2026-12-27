use super::*;

fn cli(temp: &std::path::Path) -> Cli {
    Cli {
        report: temp.join("sources.json"),
        step_summary: temp.join("summary.md"),
    }
}

#[test]
fn the_result_follows_the_minimum_and_reaches_the_step_summary() {
    let cases = [
        (
            "\"minimum\":80,\"status\":\"pass\"",
            true,
            "meets minimum 80%",
        ),
        (
            "\"minimum\":80,\"status\":\"fail\"",
            false,
            "misses minimum 80%",
        ),
        (
            "\"minimum\":null,\"status\":\"fail\"",
            true,
            "sets no minimum coverage",
        ),
    ];
    for (fields, passed, line) in cases {
        let scratch = dx_test_scratch::tempdir("coverage-gate");
        let cli = cli(scratch.path());
        let report = format!(
            "{{{fields},\"covered_lines\":1,\"eligible_lines\":2,\"cell\":\"c\",\"errors\":[\"e\"]}}"
        );
        fs::write(&cli.report, report).expect("report");
        assert_eq!(run(&cli).expect("runs"), passed, "{fields}");
        let summary = fs::read_to_string(&cli.step_summary).expect("summary");
        assert!(summary.contains(line), "{summary}");
        assert!(summary.ends_with("\ne\n"), "{summary}");
    }
}

#[test]
fn a_report_that_is_absent_or_unusable_is_an_error() {
    let scratch = dx_test_scratch::tempdir("coverage-gate-bad");
    let cli = cli(scratch.path());
    let absent = run(&cli).expect_err("absent").to_string();
    assert!(absent.contains("sources.json"), "{absent}");
    for report in ["", "{}"] {
        fs::write(&cli.report, report).expect("report");
        let error = run(&cli).expect_err(report).to_string();
        assert!(error.contains("the coverage report"), "{error}");
    }
}
