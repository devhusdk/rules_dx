#[cfg(test)]
mod bzl_sources;

#[cfg(test)]
mod tests {
    use crate::bzl_sources::{Sources, api_files, parse, snapshot, statements};
    use dx_module_bazel::{Call, ModuleFile, Value};
    use dx_path::label::{Label, repo_of};
    use serde_json::Value as Json;
    use starlark_syntax::syntax::ast::{AstExpr, AstLiteral, ExprP, StmtP};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    const RULES_DX: &str = "rules_dx";

    fn is_dev(call: &Call) -> bool {
        call.arg("dev_dependency").and_then(Value::as_ident) == Some("True")
    }

    fn bound_names<'module>(
        module: &'module ModuleFile,
        function: &'module str,
        dev: bool,
    ) -> BTreeSet<&'module str> {
        module
            .calls_named(function)
            .filter(|call| is_dev(call) == dev)
            .filter_map(|call| call.binding.as_deref())
            .collect()
    }

    fn declared_repos(module: &ModuleFile, dev: bool) -> BTreeSet<&str> {
        let extensions = bound_names(module, "use_extension", dev);
        let rules: BTreeSet<&str> = module
            .calls_named("use_repo_rule")
            .filter_map(|call| call.binding.as_deref())
            .collect();
        let mut repos = BTreeSet::new();
        for call in module.calls() {
            if call.name == "use_repo" {
                let mut arguments = call.positional.iter();
                if arguments
                    .next()
                    .and_then(Value::as_ident)
                    .is_some_and(|proxy| extensions.contains(proxy))
                {
                    repos.extend(
                        arguments
                            .filter_map(Value::as_str_literal)
                            .map(|repo| repo.value.as_str())
                            .chain(call.named.iter().map(|entry| entry.0.as_str())),
                    );
                }
            } else if is_dev(call) == dev
                && (call.name == "bazel_dep" || rules.contains(call.name.as_str()))
            {
                repos.extend(call.str("repo_name").or_else(|| call.str("name")));
            }
        }
        repos
    }

    fn package<'path>(sources: &Sources, file: &'path str) -> &'path str {
        let mut dir = file;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            if sources.contains_key(&format!("{parent}/BUILD.bazel")) {
                return parent;
            }
            dir = parent;
        }
        ""
    }

    fn own_labels(path: &str, text: &str) -> BTreeSet<String> {
        fn walk(expr: &AstExpr, resolved_here: bool, out: &mut BTreeSet<String>) {
            if let ExprP::Dot(ref receiver, ref method) = expr.node
                && method.node == "format"
                && let ExprP::Literal(AstLiteral::String(ref template)) = receiver.node
            {
                if resolved_here && repo_of(&template.node).is_some_and(|repo| repo != RULES_DX) {
                    let _new = out.insert(template.node.clone());
                }
                return;
            }
            if resolved_here && let ExprP::Literal(AstLiteral::String(ref literal)) = expr.node {
                let _new = out.insert(literal.node.clone());
            }
            let label = matches!(expr.node, ExprP::Call(ref callee, _)
                if matches!(callee.node, ExprP::Identifier(ref name) if name.node.ident == "Label"));
            expr.visit_expr(|child| walk(child, resolved_here || label, out));
        }
        let module = parse(path, text);
        let mut labels: BTreeSet<String> = module
            .loads()
            .iter()
            .map(|load| load.module_id.to_owned())
            .collect();
        for stmt in statements(module.statement()) {
            let resolved_here = !matches!(stmt.node, StmtP::Def(_));
            stmt.visit_expr(|expr| walk(expr, resolved_here, &mut labels));
        }
        labels
    }

    fn manifest_labels(path: &str, text: &str) -> BTreeSet<String> {
        let manifest: Json =
            serde_json::from_str(text).unwrap_or_else(|error| panic!("{path}: {error}"));
        let implementations = ["docs", "quality"]
            .into_iter()
            .filter_map(|key| manifest.get(key)?.get("bzl")?.as_str())
            .map(|file| format!("//{file}"));
        let rule_files = ["rule_files", "shared_rule_files"]
            .into_iter()
            .filter_map(|key| manifest.get(key)?.as_array())
            .flatten()
            .filter_map(Json::as_str)
            .map(str::to_owned);
        implementations.chain(rule_files).collect()
    }

    fn repos_a_consumer_lacks(
        module: &str,
        sources: &Sources,
        public: BTreeSet<String>,
    ) -> Vec<String> {
        let module = ModuleFile::parse(module).unwrap_or_else(|error| panic!("{error}"));
        let shipped = declared_repos(&module, false);
        let lacking: BTreeSet<&str> = declared_repos(&module, true)
            .difference(&shipped)
            .copied()
            .collect();
        let mut problems = Vec::new();
        let mut reached: BTreeMap<String, String> = public
            .into_iter()
            .map(|file| (file.clone(), file))
            .collect();
        let mut pending: Vec<String> = reached.keys().cloned().collect();
        while let Some(file) = pending.pop() {
            let source = sources
                .get(&file)
                .unwrap_or_else(|| panic!("{file} is loaded but is not in the snapshot"));
            let chain = reached.get(&file).cloned().unwrap_or_default();
            let labels = if file.ends_with("/lang.json") {
                manifest_labels(&file, source)
            } else {
                own_labels(&file, source)
            };
            for text in labels {
                if let Some(repo) = repo_of(&text).filter(|repo| *repo != RULES_DX) {
                    if lacking.contains(repo) {
                        problems.push(format!("{chain} -> {text}"));
                    }
                    continue;
                }
                let Some(label) = Label::parse(&text) else {
                    continue;
                };
                let package = if label.relative {
                    package(sources, &file)
                } else {
                    label.package
                };
                let loaded = Label { package, ..label }.file_path();
                if Path::new(&loaded)
                    .extension()
                    .is_some_and(|ext| ext == "bzl")
                    && !reached.contains_key(&loaded)
                {
                    let _new = reached.insert(loaded.clone(), format!("{chain} -> {loaded}"));
                    pending.push(loaded);
                }
            }
        }
        problems.sort();
        problems
    }

    #[test]
    fn a_consumer_has_every_repository_a_public_file_names() {
        let files = snapshot("DX_FILES_JSON");
        let manifests: Sources = files
            .iter()
            .filter(|entry| entry.0.ends_with("/lang.json"))
            .map(|(path, text)| (path.clone(), text.clone()))
            .collect();
        assert!(
            !manifests.is_empty(),
            "the snapshot has no <lang>/lang.json"
        );
        let mut public = api_files(&dx_testing::env_text("DX_API_EXTRACTED"));
        public.extend(manifests.keys().cloned());
        let mut sources = snapshot("DX_SOURCES_JSON");
        sources.extend(manifests);
        let module = files
            .get("MODULE.bazel")
            .unwrap_or_else(|| panic!("the snapshot has no MODULE.bazel"));
        assert_eq!(
            repos_a_consumer_lacks(module, &sources, public),
            Vec::<String>::new(),
            "Bazel skips a dev_dependency of a module that is not the root: drop dev_dependency from the repository in MODULE.bazel, or stop naming it here"
        );
    }

    #[test]
    fn a_repository_only_the_root_module_gets_is_reported_with_its_load_chain() {
        let module = "bazel_dep(name = \"both\")\nbazel_dep(name = \"long\", repo_name = \"short\", dev_dependency = True)\next = use_extension(\"//e:e.bzl\", \"ext\")\nuse_repo(ext, \"shared\")\next_dev = use_extension(\"//e:e.bzl\", \"ext\", dev_dependency = True)\nuse_repo(ext_dev, \"both\", \"hub\", renamed = \"theirs\")\nfiles = use_repo_rule(\"//e:f.bzl\", \"files\")\nfiles(name = \"kept\")\nfiles(name = \"texts\", dev_dependency = True)\n";
        let sources: Sources = [
            (
                "a/defs.bzl",
                "load(\"//b:sub/x.bzl\", \"x\")\n\ndef macro(name, dep = \"@hub//:caller\"):\n    x(name = name, dep = dep, tool = Label(\"@renamed//:tool\"))\n",
            ),
            ("b/BUILD.bazel", ""),
            (
                "b/sub/x.bzl",
                "load(\":y.bzl\", \"y\")\nx = rule(attrs = {\"a\": attr.label(default = \"@short//:a\"), \"b\": attr.label(default = \"@shared//:b\"), \"c\": attr.label(default = \"@both//:c\")})\n",
            ),
            (
                "b/y.bzl",
                "load(\"@texts//:t.bzl\", \"t\")\nload(\"@kept//:k.bzl\", \"k\")\n",
            ),
            ("c/unreached.bzl", "load(\"@hub//:x.bzl\", \"x\")\n"),
            (
                "d/lang.json",
                r#"{"docs": {"bzl": "d:docs.bzl"}, "quality": {"bzl": "d:quality.bzl"}, "rule_files": ["@hub//:lib.bzl", "@kept//:lib.bzl", "//d:rules.bzl"], "shared_rule_files": ["@short//:lib.bzl"]}"#,
            ),
            ("d/docs.bzl", "load(\"@hub//:docs.bzl\", \"x\")\n"),
            (
                "d/quality.bzl",
                "FILES = [Label(f) for f in [\"//{}:defs.bzl\".format(\"a\"), \"@rules_dx//{}:defs.bzl\".format(\"a\"), \"@hub//{}:defs.bzl\".format(\"a\"), \"@kept//{}:defs.bzl\".format(\"a\")]]\n",
            ),
            ("d/rules.bzl", "load(\"@texts//:rules.bzl\", \"x\")\n"),
        ]
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .into();
        assert_eq!(
            repos_a_consumer_lacks(module, &sources, api_files("//a:defs.bzl //d:lang.json")),
            [
                "a/defs.bzl -> @renamed//:tool",
                "a/defs.bzl -> b/sub/x.bzl -> @short//:a",
                "a/defs.bzl -> b/sub/x.bzl -> b/y.bzl -> @texts//:t.bzl",
                "d/lang.json -> @hub//:lib.bzl",
                "d/lang.json -> @short//:lib.bzl",
                "d/lang.json -> d/docs.bzl -> @hub//:docs.bzl",
                "d/lang.json -> d/quality.bzl -> @hub//{}:defs.bzl",
                "d/lang.json -> d/rules.bzl -> @texts//:rules.bzl",
            ]
        );
    }
}
