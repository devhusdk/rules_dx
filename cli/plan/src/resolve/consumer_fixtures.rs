use std::path::Path;

use super::rule_graph::apparent_repo_matches;
use std::fs;

const REPO: &str = "dx_consumer_fixtures";
const EVERY_LANGUAGE: &str = "consumer.json";
const MODULE_TEMPLATE: &str = "tools/testing/consumer/consumer_module.tmpl";

pub(crate) fn language<'path>(workspace: &Path, path: &'path str) -> Option<&'path str> {
    let (lang, rest) = path.split_once('/')?;
    let file = rest.strip_prefix("tests/consumer/")?;
    if file.is_empty() || !workspace.join(lang).join("lang.json").is_file() {
        return None;
    }
    Some(lang)
}

pub(in crate) fn languages(workspace: &Path, path: &str) -> Vec<String> {
    if path != MODULE_TEMPLATE {
        return language(workspace, path)
            .map(str::to_owned)
            .into_iter()
            .collect();
    }
    let Ok(entries) = fs::read_dir(workspace) else {
        return Vec::new();
    };
    let mut langs: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join("lang.json").is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    langs.sort();
    langs
}

pub(crate) fn seeds<'label>(
    external_labels: impl Iterator<Item = &'label str>,
    lang: &str,
) -> Vec<String> {
    let own = format!("{lang}.json");
    let mut seeds: Vec<String> = external_labels
        .filter(|input| {
            input
                .strip_prefix('@')
                .map(|repo| repo.strip_prefix('@').unwrap_or(repo))
                .and_then(|label| label.split_once("//:"))
                .is_some_and(|(repo, file)| {
                    apparent_repo_matches(repo, REPO) && (file == own || file == EVERY_LANGUAGE)
                })
        })
        .map(str::to_owned)
        .collect();
    seeds.sort();
    seeds
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;

    #[test]
    fn a_file_under_a_language_consumer_directory_names_its_language() {
        let scratch = dx_test_scratch::scratch("dx-consumer-fixture-language-").unwrap();
        let workspace = scratch.path();
        write(workspace, "lua/lang.json", "{}\n").unwrap();
        write(workspace, "lua/tests/consumer/hello.lua", "x\n").unwrap();
        assert_eq!(
            language(workspace, "lua/tests/consumer/hello.lua"),
            Some("lua")
        );
        assert_eq!(
            language(workspace, "lua/tests/consumer/sub/a.lua"),
            Some("lua")
        );
        assert_eq!(language(workspace, "lua/tests/other/hello.lua"), None);
        assert_eq!(language(workspace, "lua/tests/consumer/"), None);
        assert_eq!(language(workspace, "go/tests/consumer/main.go"), None);
        assert_eq!(language(workspace, "x/lua/tests/consumer/hello.lua"), None);
    }

    #[test]
    fn the_consumer_module_template_names_every_language() {
        let scratch = dx_test_scratch::scratch("dx-consumer-template-languages-").unwrap();
        let workspace = scratch.path();
        write(workspace, "lua/lang.json", "{}\n").unwrap();
        write(workspace, "go/lang.json", "{}\n").unwrap();
        write(workspace, "docs/readme.md", "x\n").unwrap();
        assert_eq!(
            languages(workspace, "tools/testing/consumer/consumer_module.tmpl"),
            ["go", "lua"]
        );
        assert_eq!(
            languages(workspace, "lua/tests/consumer/hello.lua"),
            ["lua"]
        );
        assert_eq!(
            languages(workspace, "tools/testing/consumer/other.tmpl"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn seeds_are_the_language_snapshot_and_the_snapshot_of_every_language() {
        let inputs = [
            "@dx_consumer_fixtures//:go.json",
            "@dx_consumer_fixtures//:lua.json",
            "@@+consumer_fixtures+dx_consumer_fixtures//:consumer.json",
            "@@+consumer_fixtures+other_fixtures//:lua.json",
            "@other//:lua.json",
            "@dx_consumer_fixtures//sub:lua.json",
            "//lua/tests/consumer:lua.json",
        ];
        assert_eq!(
            seeds(inputs.into_iter(), "lua"),
            [
                "@@+consumer_fixtures+dx_consumer_fixtures//:consumer.json",
                "@dx_consumer_fixtures//:lua.json",
            ]
        );
    }
}
