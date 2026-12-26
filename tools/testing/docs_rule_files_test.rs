#[cfg(test)]
mod tests {
    use dx_starlark_source::{all_bzl_files, parse, statements};
    use serde::Deserialize;
    use starlark_syntax::syntax::ast::StmtP;
    use std::collections::BTreeMap;
    use std::fs;

    const OWN_PROVIDERS: &str = "/private:providers.bzl";

    #[derive(Deserialize)]
    struct Table {
        languages: Vec<Language>,
    }

    #[derive(Deserialize)]
    struct Language {
        docs: Option<Docs>,
        name: String,
        #[serde(default)]
        rule_files: Vec<String>,
        #[serde(default)]
        shared_rule_files: Vec<String>,
    }

    #[derive(Deserialize)]
    struct Docs {
        bzl: String,
    }

    fn accepts_upstream_rules(path: &str, text: &str) -> bool {
        let module = parse(path, text).unwrap_or_else(|error| panic!("{path}: {error}"));
        !statements(module.statement()).iter().any(|statement| {
            matches!(&statement.node, StmtP::Load(load)
                if load.module.node.starts_with("//") && load.module.node.ends_with(OWN_PROVIDERS))
        })
    }

    fn unlisted(table: &str, files: &BTreeMap<String, String>) -> Vec<String> {
        let table: Table = serde_json::from_str(table).expect("languages.json");
        table
            .languages
            .into_iter()
            .filter(|language| {
                let Some(docs) = &language.docs else {
                    return false;
                };
                let path = docs.bzl.replace(':', "/");
                let text = files
                    .get(&path)
                    .unwrap_or_else(|| panic!("{}: no {path}", language.name));
                let upstream = language
                    .rule_files
                    .iter()
                    .chain(&language.shared_rule_files)
                    .any(|file| file.starts_with('@'));
                accepts_upstream_rules(&path, text) && !upstream
            })
            .map(|language| language.name)
            .collect()
    }

    #[test]
    fn a_docs_aspect_for_upstream_rules_needs_their_rule_files() {
        let files = BTreeMap::from([
            (
                "docs/upstream.bzl".to_owned(),
                "load(\"@rules_x//x:defs.bzl\", _XInfo = \"XInfo\")\n".to_owned(),
            ),
            (
                "docs/own.bzl".to_owned(),
                "load(\"//x/private:providers.bzl\", \"XInfo\")\n".to_owned(),
            ),
        ]);
        for (bzl, listed, want) in [
            ("docs:upstream.bzl", "", true),
            ("docs:upstream.bzl", r#""rule_files": [],"#, true),
            ("docs:upstream.bzl", r#""rule_files": ["//x:x.bzl"],"#, true),
            (
                "docs:upstream.bzl",
                r#""rule_files": ["@rules_x//x:lib.bzl"],"#,
                false,
            ),
            (
                "docs:upstream.bzl",
                r#""shared_rule_files": ["@rules_x//x:lib.bzl"],"#,
                false,
            ),
            ("docs:own.bzl", "", false),
        ] {
            let table = format!(
                r#"{{"languages": [{{"name": "plain"}}, {{{listed} "name": "x", "docs": {{"bzl": "{bzl}"}}}}]}}"#
            );
            assert_eq!(
                unlisted(&table, &files),
                if want { vec!["x"] } else { Vec::new() },
                "{table}"
            );
        }
    }

    #[test]
    fn every_language_with_docs_for_upstream_rules_lists_their_rule_files() {
        let root = dx_testing::runfiles_root();
        let table = fs::read_to_string(root.join("cli/families/languages.json"))
            .expect("cli/families/languages.json");
        assert_eq!(
            unlisted(&table, &all_bzl_files(&root)),
            Vec::<String>::new(),
            "list the .bzl files that define the upstream rules in rule_files or shared_rule_files of the lang.json"
        );
    }
}
