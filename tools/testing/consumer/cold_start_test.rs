//! Checks the recorded `cold_start/<stem>.txt` lists against each other and against the byte
//! budgets of `core/modules/cold_start_byte_budget.json`, without starting Bazel.
//!
//! A list ending in `_check` records analysis only, so it downloads no archive and has no budget.

#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_testing::serde_json::Value;

const ANALYSIS_SUFFIX: &str = "_check";

fn entries(text: &str) -> Vec<&str> {
    text.lines()
        .map(|line| line.split('#').next().unwrap_or_default().trim())
        .filter(|line| !line.is_empty())
        .collect()
}

fn runfile(key: &str) -> String {
    let path = dx_testing::rlocation(key.trim()).unwrap_or_else(|error| panic!("{key}: {error}"));
    dx_testing::read_text(&path)
}

fn recorded_lists() -> BTreeMap<String, String> {
    dx_testing::env_text("DX_COLD_START_LISTS")
        .split_whitespace()
        .map(|key| {
            let stem = Path::new(key)
                .file_stem()
                .unwrap_or_else(|| panic!("{key} has no file name"))
                .to_string_lossy()
                .into_owned();
            (stem, runfile(key))
        })
        .collect()
}

fn list_problems(stem: &str, text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for name in entries(text) {
        if name.contains(['@', '/', ' ', '\t']) {
            problems.push(format!("{stem}: {name} is not a canonical repository name"));
        }
        if !seen.insert(name) {
            problems.push(format!("{stem}: {name} is listed twice"));
        }
    }
    if !seen.contains("_main") {
        problems.push(format!("{stem}: the main repository _main is missing"));
    }
    problems
}

fn budget_problems(stems: &BTreeSet<&str>, budget: &Value) -> Vec<String> {
    let Some(budget) = budget.as_object() else {
        return vec!["the byte budget is not a JSON object".to_owned()];
    };
    let mut problems = Vec::new();
    for stem in stems.iter().filter(|stem| !stem.ends_with(ANALYSIS_SUFFIX)) {
        match budget.get(*stem).and_then(Value::as_u64) {
            Some(bytes) if bytes > 0 => {}
            Some(_) => problems.push(format!("{stem} has a byte budget of 0")),
            None => problems.push(format!(
                "{stem} has no byte budget in core/modules/cold_start_byte_budget.json"
            )),
        }
    }
    for key in budget.keys().collect::<BTreeSet<_>>() {
        if key.ends_with(ANALYSIS_SUFFIX) || !stems.contains(key.as_str()) {
            problems.push(format!(
                "{key} has a byte budget but no recorded build list"
            ));
        }
    }
    problems
}

#[test]
fn every_recorded_list_names_each_canonical_repository_once() {
    let lists = recorded_lists();
    assert!(!lists.is_empty(), "DX_COLD_START_LISTS names no list");
    let problems: Vec<String> = lists
        .iter()
        .flat_map(|(stem, text)| list_problems(stem, text))
        .collect();
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn every_recorded_build_list_has_a_byte_budget() {
    let lists = recorded_lists();
    let stems: BTreeSet<&str> = lists.keys().map(String::as_str).collect();
    let text = runfile(&dx_testing::env_text("DX_COLD_START_BYTE_BUDGET"));
    let budget: Value = dx_testing::serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("cold_start_byte_budget.json: {error}"));
    assert_eq!(budget_problems(&stems, &budget), Vec::<String>::new());
}

#[test]
fn a_list_with_a_duplicate_a_label_or_no_main_repository_is_reported() {
    assert_eq!(
        list_problems("go", "# header\n_main\na+  # why\na+\n@b//c\n"),
        [
            "go: a+ is listed twice",
            "go: @b//c is not a canonical repository name",
        ]
    );
    assert_eq!(
        list_problems("go", "a+\n"),
        ["go: the main repository _main is missing"]
    );
}

#[test]
fn a_build_list_without_a_budget_and_a_budget_without_a_list_are_reported() {
    let stems: BTreeSet<&str> = ["go", "java", "java_check"].into_iter().collect();
    let budget = dx_testing::serde_json::json!({"go": 1000, "java": 0, "rust": 7, "java_check": 3});
    assert_eq!(
        budget_problems(&stems, &budget),
        [
            "java has a byte budget of 0",
            "java_check has a byte budget but no recorded build list",
            "rust has a byte budget but no recorded build list",
        ]
    );
}

const FILE_INPUT_CALLS: [&str; 3] = ["mctx.read(", "mctx.path(", "mctx.watch("];

fn extension_body(source: &str, implementation: &str) -> String {
    let head = format!("def {implementation}(");
    let mut lines = source
        .lines()
        .skip_while(|line| !line.starts_with(&head))
        .peekable();
    assert!(
        lines.peek().is_some(),
        "{implementation} is not in the extension source"
    );
    lines
        .enumerate()
        .take_while(|(index, line)| {
            *index == 0 || line.is_empty() || line.starts_with(char::is_whitespace)
        })
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn file_inputs(body: &str) -> usize {
    FILE_INPUT_CALLS
        .iter()
        .map(|call| body.matches(call).count())
        .sum()
}

#[test]
fn dx_pins_records_at_most_the_budgeted_file_inputs() {
    let source = runfile(&dx_testing::env_text("DX_PINS_EXTENSION"));
    let budget: Value =
        dx_testing::serde_json::from_str(&runfile(&dx_testing::env_text("DX_RESTART_BUDGET")))
            .unwrap_or_else(|error| panic!("restart_budget.json: {error}"));
    let max = budget
        .pointer("/dx_pins/max_file_inputs")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("restart_budget.json has no dx_pins.max_file_inputs"));
    let inputs = file_inputs(&extension_body(&source, "_dx_pins_impl"));
    assert!(
        u64::try_from(inputs).is_ok_and(|inputs| inputs <= max),
        "dx_pins reads {inputs} files itself and Bazel restarts it once per file; read them in the repository rules, or from core/private/pins_data.bzl (budget {max})"
    );
}

#[test]
fn file_inputs_count_every_read_path_and_watch_of_the_implementation_only() {
    let source = "def _impl(mctx):\n    a = mctx.read(x)\n    mctx.watch(y)\n    return mctx.path(z)\n\nx = mctx.read(w)\n\ndx_pins = module_extension(";
    assert_eq!(file_inputs(&extension_body(source, "_impl")), 3);
}
