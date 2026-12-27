#[cfg(test)]
mod tests {
    fn without_checks(paths: &[String], rules: &str) -> Vec<String> {
        let settled = dx_plan::resolve::settled_files(rules.as_bytes()).unwrap();
        dx_adopt::sources_by_name(paths)
            .filter(|path| !settled.contains(*path))
            .cloned()
            .collect()
    }

    fn all_paths() -> Vec<String> {
        let text = dx_testing::read(&dx_testing::env_file("DX_ALL_PATHS_JSON"));
        serde_json::from_str(&text).unwrap()
    }

    fn rules(variable: &str) -> String {
        dx_testing::read(&dx_testing::env_file(variable))
    }

    #[test]
    fn finds_each_source_without_checks() {
        let samples = "tools/testing/opt_out_tags/samples/";
        let mut paths = all_paths();
        paths.retain(|path| path.starts_with(samples));
        paths.push(format!("{samples}in_no_target.sh"));
        assert_eq!(
            without_checks(&paths, &rules("DX_SAMPLE_RULES")),
            ["only_data.sh", "without_tag.sh", "in_no_target.sh"]
                .map(|name| format!("{samples}{name}")),
        );
    }

    #[test]
    fn every_source_has_checks_or_is_a_negative_fixture() {
        let unchecked = without_checks(&all_paths(), &rules("DX_RULES"));
        assert!(
            unchecked.is_empty(),
            "no target with checks holds these files: list each in the library, binary or test of its language, or, when it is broken on purpose, in a filegroup tagged negative-fixture, no-format, no-lint and no-typecheck:\n{}",
            unchecked.join("\n"),
        );
    }
}
