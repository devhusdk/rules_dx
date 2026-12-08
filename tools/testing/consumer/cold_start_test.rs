//! Checks the recorded `cold_start/<stem>.txt` lists against each other and against the byte
//! budgets of `core/modules/cold_start_byte_budget.json`, without starting Bazel.
//!
//! A list ending in `_check` records analysis only, so it downloads no archive and has no budget.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use dx_testing::serde_json;
    use dx_testing::serde_json::Value;

    const ANALYSIS_SUFFIX: &str = "_check";

    fn entries(text: &str) -> Vec<&str> {
        text.lines()
            .map(|line| line.split('#').next().unwrap_or_default().trim())
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn runfile(key: &str) -> String {
        let path =
            dx_testing::rlocation(key.trim()).unwrap_or_else(|error| panic!("{key}: {error}"));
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
        let Some(object) = budget.as_object() else {
            return vec!["the byte budget is not a JSON object".to_owned()];
        };
        let mut problems = Vec::new();
        for stem in stems.iter().filter(|stem| !stem.ends_with(ANALYSIS_SUFFIX)) {
            match object.get(*stem).and_then(Value::as_u64) {
                Some(bytes) if bytes > 0 => {}
                Some(_) => problems.push(format!("{stem} has a byte budget of 0")),
                None => problems.push(format!(
                    "{stem} has no byte budget in core/modules/cold_start_byte_budget.json"
                )),
            }
        }
        for key in object.keys() {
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
        let budget: Value = serde_json::from_str(&text)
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
        let budget = dx_testing::serde_json::json!({"go": 1000i32, "java": 0i32, "rust": 7i32, "java_check": 3i32});
        assert_eq!(
            budget_problems(&stems, &budget),
            [
                "java has a byte budget of 0",
                "java_check has a byte budget but no recorded build list",
                "rust has a byte budget but no recorded build list",
            ]
        );
    }
}
