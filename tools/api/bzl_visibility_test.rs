#[cfg(test)]
mod tests {
    use starlark_syntax::syntax::ast::{AstStmt, ExprP, StmtP};
    use starlark_syntax::syntax::{AstModule, Dialect};
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    type Sources = BTreeMap<String, String>;

    fn statements(stmt: &AstStmt) -> &[AstStmt] {
        if let StmtP::Statements(ref items) = stmt.node {
            items
        } else {
            core::slice::from_ref(stmt)
        }
    }

    fn sets_visibility(stmt: &AstStmt) -> bool {
        let StmtP::Expression(ref expr) = stmt.node else {
            return false;
        };
        let ExprP::Call(ref callee, _) = expr.node else {
            return false;
        };
        matches!(callee.node, ExprP::Identifier(ref name) if name.node.ident == "visibility")
    }

    fn declares_visibility(path: &str, text: &str) -> bool {
        let module = AstModule::parse(path, text.to_owned(), &Dialect::Extended)
            .unwrap_or_else(|error| panic!("{error}"));
        statements(module.statement()).iter().any(sets_visibility)
    }

    fn public_paths(labels: &str) -> BTreeSet<String> {
        labels
            .split_whitespace()
            .map(|label| label.trim_start_matches('/').replace(':', "/"))
            .collect()
    }

    fn undeclared(sources: &Sources, public: &BTreeSet<String>) -> Vec<String> {
        sources
            .iter()
            .filter(|entry| Path::new(entry.0).extension().is_some_and(|ext| ext == "bzl"))
            .filter(|entry| !public.contains(entry.0))
            .filter(|entry| !declares_visibility(entry.0, entry.1))
            .map(|entry| {
                format!(
                    "{}: any package can load it: call visibility() after the loads with the packages that load it, or list it in `_STARLARK_SRCS` in tools/api/BUILD.bazel if it is public",
                    entry.0
                )
            })
            .collect()
    }

    #[test]
    fn every_internal_bzl_file_declares_its_load_visibility() {
        let path = dx_testing::env_file("DX_SOURCES_JSON");
        let text =
            fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let sources: Sources =
            serde_json::from_str(&text).unwrap_or_else(|error| panic!("sources.json: {error}"));
        let public = public_paths(&dx_testing::env_text("DX_API_EXTRACTED"));
        let unknown: Vec<&String> = public
            .iter()
            .filter(|bzl| !sources.contains_key(*bzl))
            .collect();
        assert!(unknown.is_empty(), "not in the snapshot: {unknown:?}");
        let found = undeclared(&sources, &public);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn only_a_top_level_call_declares_visibility() {
        let sources: Sources = [
            ("a/BUILD.bazel", "x()\n"),
            ("a/defs.bzl", "A = 1\n"),
            (
                "a/private/call.bzl",
                "\"\"\"Doc.\"\"\"\n\nvisibility([\"//a\"])\n",
            ),
            ("a/private/doc.bzl", "\"\"\"visibility(\"private\")\"\"\"\n"),
            ("a/private/only.bzl", "visibility(\"private\")\n"),
            (
                "a/private/nested.bzl",
                "def f():\n    visibility(\"private\")\n",
            ),
            ("b/defs.bzl", "B = rule(visibility = [])\n"),
        ]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into();
        let found = undeclared(&sources, &public_paths("//a:defs.bzl"));
        let files: Vec<&str> = found
            .iter()
            .filter_map(|line| line.split(':').next())
            .collect();
        assert_eq!(
            files,
            ["a/private/doc.bzl", "a/private/nested.bzl", "b/defs.bzl"]
        );
    }
}
