use super::analyzers::seen;
use super::fixtures::{
    Fixture, Request, Tool, batched_request, named_without_a_run, parsed, plan_fixture, stable,
    step_run,
};
use quality_exec::schema::Plan;
use quality_result::proto::Severity;
use std::fs;

const PERLTIDY: Tool = Tool {
    class: "perl",
    file: "a.pl",
    id: "perltidy",
};
const LATIN_1: &[u8] = b"use strict;\nis( city(), \"K\xf8ge\" );\n";

fn planned(files: &[(&str, &str)]) -> (Fixture, Plan) {
    let request: Request = batched_request(&PERLTIDY, "format", files);
    for (rel, text) in files {
        if text.is_empty() {
            fs::write(request.1.join(rel), LATIN_1).unwrap();
        }
    }
    plan_fixture(request)
}

fn not_utf8() -> (String, String, Severity) {
    (
        "t/name.t".to_owned(),
        "not-utf8".to_owned(),
        Severity::Error,
    )
}

#[test]
fn a_file_that_is_not_utf8_is_one_finding_and_the_other_files_are_still_checked() {
    let (fixture, plan) = planned(&[("lib/Name.pm", "1;\n"), ("t/name.t", "")]);
    let stage = &plan.stages[0];
    assert_eq!(stage.files, ["lib/Name.pm"]);
    assert_eq!(plan.sources.keys().collect::<Vec<_>>(), ["lib/Name.pm"]);
    assert!(plan.context.contains_key("t/name.t"));
    let mut clean = step_run(&plan, 0, 0);
    clean.stdout = b"1;\n".to_vec();
    let result = parsed(&fixture, &stable(vec![clean])).unwrap();
    assert_eq!(
        result
            .original_snapshot
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["lib/Name.pm", "t/name.t"]
    );
    assert_eq!(
        seen(&result.initial_diagnostics),
        [("t/name.t", "not-utf8")]
    );
}

#[test]
fn a_target_with_only_a_file_that_is_not_utf8_runs_no_tool_and_names_the_line() {
    let (fixture, plan) = planned(&[("t/name.t", "")]);
    assert_eq!(plan.stages[0].checks, Vec::new());
    assert!(plan.sources.is_empty());
    assert_eq!(named_without_a_run(&fixture), [not_utf8()]);
    let result = parsed(&fixture, &stable(Vec::new())).unwrap();
    let found = &result.initial_diagnostics[0];
    assert_eq!(found.message, "the file is not UTF-8");
    assert_eq!(
        found.start_byte,
        Some(LATIN_1.iter().position(|byte| *byte == 0xf8).unwrap() as u64)
    );
    assert_eq!(result.replacements, Vec::new());
}
