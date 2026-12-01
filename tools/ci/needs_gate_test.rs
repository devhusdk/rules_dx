#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use std::process::Command;

fn run(needs: &str, required: &str, skippable: &str) -> (i32, String) {
    let done = Command::new(dx_testing::env_file("DX_NODE"))
        .arg(dx_testing::env_file("DX_NEEDS_GATE_CJS"))
        .env_clear()
        .env("INPUT_NEEDS", needs)
        .env("INPUT_REQUIRED", required)
        .env("INPUT_SKIPPABLE", skippable)
        .output()
        .expect("run node");
    let mut output = String::from_utf8_lossy(&done.stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&done.stderr));
    (done.status.code().unwrap_or(-1), output)
}

fn needs(results: &[(&str, &str)]) -> String {
    let entries: Vec<String> = results
        .iter()
        .map(|(job, result)| format!("\"{job}\": {{\"result\": \"{result}\", \"outputs\": {{}}}}"))
        .collect();
    format!("{{{}}}", entries.join(","))
}

#[test]
fn all_success_passes() {
    let (code, output) = run(
        &needs(&[("check", "success"), ("hosts", "success")]),
        "",
        "",
    );
    assert_eq!(code, 0, "{output}");
}

#[test]
fn a_failed_or_cancelled_job_fails_even_when_skips_are_allowed() {
    for result in ["failure", "cancelled"] {
        let (code, output) = run(
            &needs(&[("check", "success"), ("dogfood", result)]),
            "",
            "all",
        );
        assert_eq!(code, 1, "{output}");
        assert!(output.contains(&format!("dogfood={result}")), "{output}");
    }
}

#[test]
fn a_skipped_job_passes_only_when_skippable_and_not_required() {
    let skipped = needs(&[("check", "success"), ("dogfood", "skipped")]);
    assert_eq!(run(&skipped, "check", "all").0, 0);
    assert_eq!(run(&skipped, "", "dogfood").0, 0);
    let (code, output) = run(&skipped, "dogfood", "all");
    assert_eq!(code, 1, "{output}");
    assert!(output.contains("dogfood=skipped"), "{output}");
    assert_eq!(run(&skipped, "", "").0, 1);
    assert_eq!(run(&skipped, "", "changes").0, 1);
}

#[test]
fn a_required_job_missing_from_needs_fails() {
    let (code, output) = run(&needs(&[("check", "success")]), "preflight", "all");
    assert_eq!(code, 1, "{output}");
    assert!(output.contains("preflight=missing"), "{output}");
}
