#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use starlark_syntax::syntax::ast::{AssignTargetP, AstStmt, StmtP};
    use starlark_syntax::syntax::top_level_stmts::top_level_stmts;
    use starlark_syntax::syntax::{AstModule, Dialect};
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;

    type Files = BTreeMap<String, String>;

    fn snapshot(var: &str) -> Files {
        let path = dx_testing::env_file(var);
        let text =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    fn defined_name(stmt: &AstStmt) -> Option<&str> {
        if let StmtP::Def(ref def) = stmt.node {
            return Some(def.name.node.ident.as_str());
        }
        let StmtP::Assign(ref assign) = stmt.node else {
            return None;
        };
        let AssignTargetP::Identifier(ref ident) = assign.lhs.node else {
            return None;
        };
        Some(ident.node.ident.as_str())
    }

    fn exported_rules(path: &str, text: &str) -> BTreeSet<String> {
        let module = AstModule::parse(path, text.to_owned(), &Dialect::Extended)
            .unwrap_or_else(|error| panic!("{error}"));
        top_level_stmts(module.statement())
            .into_iter()
            .filter_map(defined_name)
            .filter(|name| name.starts_with(|first: char| first.is_ascii_lowercase()))
            .map(str::to_owned)
            .collect()
    }

    fn listed_rules(lang: &str, manifests: &Files) -> Option<BTreeSet<String>> {
        let text = manifests.get(&format!("{lang}/lang.json"))?;
        let manifest: Value =
            serde_json::from_str(text).unwrap_or_else(|error| panic!("{lang}/lang.json: {error}"));
        let names = manifest["entry_points"]
            .as_array()
            .unwrap_or_else(|| panic!("{lang}/lang.json: entry_points is not a list"));
        Some(
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        )
    }

    fn mismatches(public: &[&str], sources: &Files, manifests: &Files) -> Vec<String> {
        let mut exported: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for label in public {
            let (lang, file) = label
                .strip_prefix("//")
                .and_then(|rest| rest.split_once(':'))
                .unwrap_or_else(|| panic!("{label} is not //package:file"));
            if file == "extensions.bzl" {
                continue;
            }
            let path = format!("{lang}/{file}");
            let text = sources
                .get(&path)
                .unwrap_or_else(|| panic!("{path} is not in the snapshot"));
            exported
                .entry(lang)
                .or_default()
                .extend(exported_rules(&path, text));
        }
        exported
            .iter()
            .filter_map(|(lang, rules)| Some((lang, rules, listed_rules(lang, manifests)?)))
            .flat_map(|(lang, rules, listed)| {
                let missing = rules
                    .difference(&listed)
                    .map(|name| format!("{lang}/lang.json: add {name} to entry_points"));
                let unknown = listed.difference(rules).map(|name| {
                    format!("{lang}/lang.json: no public .bzl file of //{lang} exports {name}")
                });
                missing.chain(unknown).collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn entry_points_equal_the_rules_of_the_public_bzl_files() {
        let public = dx_testing::env_text("DX_API_EXTRACTED");
        let labels: Vec<&str> = public.split_whitespace().collect();
        let found = mismatches(
            &labels,
            &snapshot("DX_SOURCES_JSON"),
            &snapshot("DX_FILES_JSON"),
        );
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn every_public_file_counts_but_only_its_rules_do() {
        let sources: Files = [
            (
                "a/defs.bzl",
                "load(\":x.bzl\", \"a_loaded\")\nAInfo = provider()\na_rule = _a_rule\n",
            ),
            (
                "a/more.bzl",
                "def a_macro(name):\n    inner = name\n\ndef _a_private():\n    pass\n",
            ),
            ("a/extensions.bzl", "a = module_extension()\n"),
            ("core/defs.bzl", "core_rule = _core_rule\n"),
        ]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into();
        let manifest = json!({"entry_points": ["a_rule", "a_gone"]}).to_string();
        let manifests: Files = [("a/lang.json".to_owned(), manifest)].into();
        let found = mismatches(
            &[
                "//a:defs.bzl",
                "//a:extensions.bzl",
                "//a:more.bzl",
                "//core:defs.bzl",
            ],
            &sources,
            &manifests,
        );
        assert_eq!(
            found,
            [
                "a/lang.json: add a_macro to entry_points",
                "a/lang.json: no public .bzl file of //a exports a_gone",
            ]
        );
    }
}
