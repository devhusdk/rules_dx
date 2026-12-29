#[cfg(test)]
mod tests {
    use core::slice;
    use dx_adopt::CiProvider;
    use std::collections::BTreeSet;
    use std::fs;

    const ATTRIBUTES: &str = ".gitattributes";
    const MARK: &str = "linguist-generated";

    fn committed() -> Vec<(String, String)> {
        dx_testing::env_rootpaths("DX_GITATTRIBUTES")
            .iter()
            .map(|path| {
                let text = fs::read_to_string(path.resolve()).expect("attributes");
                (path.as_str().to_owned(), text)
            })
            .collect()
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

    fn marked(attributes: &[(String, String)], paths: &BTreeSet<String>) -> BTreeSet<String> {
        let scratch = dx_test_scratch::tempdir("dx-attributes-");
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        for (path, text) in attributes {
            dx_testing::write(&scratch.path().join(path), text);
        }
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
        let mut expected = marked(&[(ATTRIBUTES.to_owned(), scaffolded())], &paths);
        expected.extend(generated);
        assert_eq!(marked(&committed(), &paths), expected);
    }

    #[test]
    fn no_mark_is_stale() {
        let generated = queried("DX_GENERATED_FILES");
        let scaffolded = scaffolded();
        let known = mark_lines(&scaffolded);
        let stale: Vec<(String, String)> = committed()
            .iter()
            .flat_map(|(path, text)| {
                mark_lines(text)
                    .into_iter()
                    .map(|line| (path.clone(), line.to_owned()))
            })
            .filter(|(_, line)| !known.contains(line.as_str()))
            .filter(|mark| marked(slice::from_ref(mark), &generated).is_empty())
            .collect();
        assert_eq!(stale, Vec::<(String, String)>::new());
    }
}
