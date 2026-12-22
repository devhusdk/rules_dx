extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    fn entries(text: &str) -> Vec<&str> {
        text.lines()
            .map(|line| line.split('#').next().unwrap_or_default().trim())
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn runfile(key: &str) -> String {
        let path =
            dx_testing::rlocation(key.trim()).unwrap_or_else(|error| panic!("{key}: {error}"));
        dx_testing::read(&path)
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
}
