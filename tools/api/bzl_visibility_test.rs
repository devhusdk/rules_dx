#[cfg(test)]
mod bzl_sources;

#[cfg(test)]
mod tests {
    use crate::bzl_sources::{Sources, api_files, parse, snapshot, statements};
    use starlark_syntax::syntax::ast::{AstStmt, ExprP, StmtP};
    use std::collections::BTreeSet;
    use std::path::Path;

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
        statements(parse(path, text).statement())
            .iter()
            .any(sets_visibility)
    }

    fn undeclared(sources: &Sources, public: &BTreeSet<String>) -> Vec<String> {
        sources
            .iter()
            .filter(|entry| Path::new(entry.0).extension().is_some_and(|ext| ext == "bzl"))
            .filter(|entry| !public.contains(entry.0))
            .filter(|entry| !declares_visibility(entry.0, entry.1))
            .map(|entry| {
                format!(
                    "{}: any package can load it: call visibility() after the loads with the packages that load it, or give it a public name from `_PUBLIC_NAMES` in tools/api/public_bzl_repo.bzl",
                    entry.0
                )
            })
            .collect()
    }

    #[test]
    fn every_internal_bzl_file_declares_its_load_visibility() {
        let sources = snapshot("DX_SOURCES_JSON");
        let public = api_files(&dx_testing::env_text("DX_API_EXTRACTED"));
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
        let found = undeclared(&sources, &api_files("//a:defs.bzl"));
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
