#[cfg(test)]
mod tests {
    use dx_adopt::CiProvider;
    use std::collections::BTreeSet;
    use std::fs;

    const ATTRIBUTES: &str = ".gitattributes";
    const MARK: &str = "linguist-generated";

    fn committed() -> String {
        fs::read_to_string(dx_testing::env_file("DX_GITATTRIBUTES")).expect("attributes")
    }

    fn scaffolded() -> String {
        let scratch = dx_test_scratch::tempdir("dx-attributes-plan-");
        dx_adopt::plan_init_files_at(
            scratch.path(),
            "demo",
            Some(CiProvider::Github),
            dx_adopt::scaffold::Deployments::Absent,
        )
        .expect("plan")
        .into_iter()
        .find(|file| file.path == ATTRIBUTES)
        .expect(ATTRIBUTES)
        .content
    }

    fn queried(var: &str) -> BTreeSet<String> {
        let labels = fs::read_to_string(dx_testing::env_file(var)).expect("query output");
        let paths: BTreeSet<String> = labels
            .lines()
            .map(|label| {
                label
                    .trim_start_matches('/')
                    .replacen(':', "/", 1)
                    .trim_start_matches('/')
                    .to_owned()
            })
            .collect();
        assert!(!paths.is_empty(), "{var} lists no file");
        paths
    }

    fn marked(attributes: &str, paths: &BTreeSet<String>) -> BTreeSet<String> {
        let scratch = dx_test_scratch::tempdir("dx-attributes-");
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        dx_testing::write(&scratch.path().join(ATTRIBUTES), attributes);
        dx_test_git::paths_with_attribute(scratch.path(), MARK, "true", &paths)
            .into_iter()
            .collect()
    }

    fn mark_lines(attributes: &str) -> BTreeSet<&str> {
        attributes
            .lines()
            .filter(|line| line.contains(MARK))
            .collect()
    }

    #[test]
    fn exactly_the_generated_files_and_locks_are_marked() {
        let generated = queried("DX_GENERATED_FILES");
        let mut paths = queried("DX_GENERATED_NEIGHBOURS");
        paths.extend(generated.iter().cloned());
        let mut expected = marked(&scaffolded(), &paths);
        expected.extend(generated);
        assert_eq!(marked(&committed(), &paths), expected);
    }

    #[test]
    fn no_mark_is_stale() {
        let generated = queried("DX_GENERATED_FILES");
        let committed = committed();
        let scaffolded = scaffolded();
        let stale: Vec<&str> = mark_lines(&committed)
            .difference(&mark_lines(&scaffolded))
            .copied()
            .filter(|line| marked(line, &generated).is_empty())
            .collect();
        assert_eq!(stale, Vec::<&str>::new());
    }
}
