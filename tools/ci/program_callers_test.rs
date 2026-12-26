#[cfg(test)]
mod tests {
    use dx_starlark_source::{parse, string_literal, visit_exprs};
    use serde_json::Value;
    use starlark_syntax::syntax::ast::{ArgumentP, AstExpr, ExprP};
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    const PROGRAMS: &str = "tools/ci/";
    const SCRIPTS: [&str; 3] = [".sh", ".ps1", ".psm1"];
    const TEST_SCRIPTS: [&str; 2] = [".Tests.ps1", ".Describe.ps1"];
    const TOOL_ATTRIBUTES: [&str; 2] = ["tool", "tools"];

    const UNCALLED: [(&str, &str); 1] = [(
        "tools/ci/maintenance/fake_github.sh",
        "maintenance_scripts_test runs it in place of gh",
    )];

    #[derive(Debug)]
    struct Program {
        file: Option<String>,
        label: Option<String>,
    }

    impl Program {
        fn name(&self) -> &str {
            self.label
                .as_deref()
                .or(self.file.as_deref())
                .unwrap_or_default()
        }

        fn is_named_by(&self, word: &str, folder: &str) -> bool {
            let word = word.rsplit("//").next().unwrap_or(word);
            let word = word.trim_start_matches("./").trim_start_matches('/');
            let path = Path::new(word);
            let file = self.file.as_deref().is_some_and(|file| {
                path.ends_with(file) || file.rsplit_once('/') == Some((folder, word))
            });
            file || self
                .label
                .as_deref()
                .is_some_and(|label| word == label || path.ends_with(label.replace(':', "/")))
        }
    }

    fn is_script(path: &str) -> bool {
        path.starts_with(PROGRAMS)
            && SCRIPTS.iter().any(|suffix| path.ends_with(suffix))
            && !TEST_SCRIPTS.iter().any(|suffix| path.ends_with(suffix))
    }

    fn is_bzl(path: &str) -> bool {
        Path::new(path)
            .extension()
            .is_some_and(|extension| extension == "bzl")
    }

    fn folder_of(path: &str) -> &str {
        path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }

    fn words(code: &str) -> impl Iterator<Item = &str> {
        code.split(|letter: char| !letter.is_ascii_alphanumeric() && !"_-./:".contains(letter))
            .filter(|word| !word.is_empty())
    }

    fn exprs<'ast>(
        root: &'ast starlark_syntax::syntax::AstModule,
        visit: &mut impl FnMut(&'ast AstExpr),
    ) {
        root.statement().visit_expr(|expr| visit_exprs(expr, visit));
    }

    fn strings(expr: &AstExpr) -> Vec<String> {
        let mut found = Vec::new();
        visit_exprs(expr, &mut |part| {
            found.extend(string_literal(part).map(str::to_owned));
        });
        found
    }

    fn calls(path: &str, text: &str) -> Vec<(String, BTreeMap<String, Vec<String>>)> {
        let module = parse(path, text).unwrap_or_else(|error| panic!("{path}: {error}"));
        let mut found = Vec::new();
        exprs(&module, &mut |expr| {
            let ExprP::Call(ref callee, ref args) = expr.node else {
                return;
            };
            let ExprP::Identifier(ref rule) = callee.node else {
                return;
            };
            let attributes = args
                .args
                .iter()
                .filter_map(|arg| match arg.node {
                    ArgumentP::Named(ref name, ref value) => {
                        Some((name.node.clone(), strings(value)))
                    }
                    _ => None,
                })
                .collect();
            found.push((rule.node.ident.clone(), attributes));
        });
        found
    }

    fn is_binary(rule: &str) -> bool {
        rule.ends_with("_binary") && rule != "run_binary"
    }

    fn binaries(path: &str, text: &str) -> Vec<Program> {
        let folder = folder_of(path);
        let first = |attributes: &BTreeMap<String, Vec<String>>, name: &str| {
            let values = attributes.get(name)?;
            values.first().cloned()
        };
        calls(path, text)
            .into_iter()
            .filter(|(rule, _)| is_binary(rule))
            .map(|(_, attributes)| Program {
                file: first(&attributes, "main").map(|main| format!("{folder}/{main}")),
                label: first(&attributes, "name").map(|name| format!("{folder}:{name}")),
            })
            .collect()
    }

    fn rule_words(path: &str, text: &str) -> Vec<String> {
        if is_bzl(path) {
            let module = parse(path, text).unwrap_or_else(|error| panic!("{path}: {error}"));
            let mut found = Vec::new();
            exprs(&module, &mut |expr| {
                found.extend(string_literal(expr).map(str::to_owned));
            });
            return found;
        }
        let folder = folder_of(path);
        calls(path, text)
            .into_iter()
            .filter(|(rule, _)| !rule.ends_with("_test"))
            .flat_map(|(_, attributes)| attributes)
            .filter(|(name, _)| TOOL_ATTRIBUTES.contains(&name.as_str()))
            .flat_map(|(_, labels)| labels)
            .map(|label| match label.strip_prefix(':') {
                Some(name) => format!("{folder}:{name}"),
                None => label,
            })
            .collect()
    }

    fn steps(document: &Value) -> Vec<&Value> {
        let jobs = ci_workflow::jobs_of(document);
        jobs.into_iter()
            .map(|(_, job)| job)
            .chain(document.get("runs"))
            .flat_map(ci_workflow::steps_of)
            .collect()
    }

    fn workflow_words(path: &str, text: &str) -> Vec<String> {
        let document = ci_workflow::parse(path, text).expect("workflow YAML");
        steps(&document)
            .into_iter()
            .flat_map(ci_workflow::step_code)
            .flat_map(words)
            .map(str::to_owned)
            .collect()
    }

    #[derive(Default)]
    struct Tree {
        paths: Vec<String>,
        scripts: BTreeMap<String, String>,
        starlark: BTreeMap<String, String>,
        workflows: BTreeMap<String, String>,
    }

    impl Tree {
        fn programs(&self) -> Vec<Program> {
            let scripts = self
                .paths
                .iter()
                .filter(|path| is_script(path))
                .map(|path| Program {
                    file: Some(path.clone()),
                    label: None,
                });
            self.starlark
                .iter()
                .filter(|(path, _)| path.starts_with(PROGRAMS) && !is_bzl(path))
                .flat_map(|(path, text)| binaries(path, text))
                .chain(scripts)
                .collect()
        }

        fn callers(&self) -> Vec<(&str, Vec<String>)> {
            let rules = self
                .starlark
                .iter()
                .map(|(path, text)| (path, rule_words(path, text)));
            let workflows = self
                .workflows
                .iter()
                .map(|(path, text)| (path, workflow_words(path, text)));
            let scripts = self
                .scripts
                .iter()
                .map(|(path, text)| (path, words(text).map(str::to_owned).collect()));
            rules
                .chain(workflows)
                .chain(scripts)
                .map(|(path, found)| (path.as_str(), found))
                .collect()
        }

        fn problems(&self, uncalled: &[(&str, &str)]) -> Vec<String> {
            let callers = self.callers();
            let unread = self
                .paths
                .iter()
                .filter(|path| is_script(path) && !self.scripts.contains_key(*path))
                .map(|path| format!("{path} is not in the data of program_callers_test"));
            let programs = self.programs();
            let idle: BTreeSet<&str> = programs
                .iter()
                .filter(|program| {
                    !callers.iter().any(|(path, found)| {
                        program.file.as_deref() != Some(*path)
                            && found
                                .iter()
                                .any(|word| program.is_named_by(word, folder_of(path)))
                    })
                })
                .map(Program::name)
                .collect();
            let missing = idle
                .iter()
                .filter(|name| !uncalled.iter().any(|(known, _)| known == *name))
                .map(|name| {
                    format!(
                        "no workflow, action, rule or script calls {name}: call it or delete it"
                    )
                });
            let stale = uncalled
                .iter()
                .filter(|(name, _)| !idle.contains(name))
                .map(|(name, reason)| {
                    format!("{name} is listed as uncalled ({reason}) but is gone or has a caller")
                });
            unread.chain(missing).chain(stale).collect()
        }
    }

    fn json<T: serde::de::DeserializeOwned>(variable: &str) -> T {
        serde_json::from_str(&dx_testing::read(&dx_testing::env_file(variable)))
            .unwrap_or_else(|error| panic!("{variable}: {error}"))
    }

    fn texts(variable: &str) -> BTreeMap<String, String> {
        dx_testing::env_text(variable)
            .split_whitespace()
            .map(|path| path.strip_prefix("./").unwrap_or(path))
            .map(|path| (path.to_owned(), dx_testing::read_runfiles(path)))
            .collect()
    }

    #[test]
    fn every_ci_program_has_a_caller() {
        let mut workflows = texts("DX_ACTIONS");
        workflows.extend(texts("DX_WORKFLOWS"));
        let tree = Tree {
            paths: json("DX_ALL_PATHS_JSON"),
            scripts: texts("DX_SCRIPTS"),
            starlark: json("DX_SOURCES_JSON"),
            workflows,
        };
        let found = tree.problems(&UNCALLED);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    fn sample(build: &str, run: &str, scripts: &[(&str, &str)]) -> Tree {
        let owned = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
                .collect()
        };
        let workflow = serde_json::json!({"jobs": {"job": {"steps": [{"run": run}]}}}).to_string();
        Tree {
            paths: scripts.iter().map(|(path, _)| (*path).to_owned()).collect(),
            scripts: owned(scripts),
            starlark: owned(&[("tools/ci/x/BUILD.bazel", build)]),
            workflows: owned(&[(".github/workflows/x.yml", &workflow)]),
        }
    }

    #[test]
    fn a_program_is_called_by_path_label_or_neighbour() {
        let binary = "rust_binary(name = \"tool_bin\", srcs = [\"main.rs\"])\n";
        let python = "python_binary(name = \"tool_bin\", main = \"tool.py\")\n";
        let ruled = format!("{binary}run_binary(name = \"out\", tool = \":tool_bin\")\n");
        let tested = format!("{binary}rust_test(name = \"t\", tools = [\":tool_bin\"])\n");
        let listed = format!("{binary}filegroup(name = \"all\", srcs = [\":tool_bin\"])\n");
        let a = ("tools/ci/x/a.sh", "bash \"${0%/*}/b.sh\"");
        let b = ("tools/ci/x/b.sh", "true");
        let far = ("tools/ci/y/b.sh", "true");
        let itself = ("tools/ci/x/a.sh", "echo a.sh");
        for (build, run, scripts, idle) in [
            (binary, "bazel run //tools/ci/x:tool_bin", vec![], 0),
            (
                binary,
                "bazel run \"@$REPO//tools/ci/x:tool_bin\" -- all",
                vec![],
                0,
            ),
            (binary, "\"$bin/tools/ci/x/tool_bin\" --out x", vec![], 0),
            (binary, "bazel run //tools/ci/x:tool_bin_other", vec![], 1),
            (python, "python3 tools/ci/x/tool.py", vec![], 0),
            (python, "python3 tools/ci/y/tool.py", vec![], 1),
            (&ruled, "true", vec![], 0),
            (&tested, "true", vec![], 1),
            (&listed, "true", vec![], 1),
            ("", "./tools/ci/x/a.sh", vec![a, b], 0),
            ("", "bash \"${TEMP}/source/tools/ci/x/a.sh\"", vec![a, b], 0),
            ("", "true", vec![a, b], 1),
            ("", "bash tools/ci/x/a.sh", vec![a, far], 1),
            ("", "true", vec![itself], 1),
        ] {
            let found = sample(build, run, &scripts).problems(&[]);
            assert_eq!(found.len(), idle, "{run}: {found:?}");
        }
    }

    #[test]
    fn a_listed_program_with_a_caller_is_a_problem() {
        let helper = ("tools/ci/x/a.sh", "true");
        let uncalled = [(helper.0, "a test helper")];
        let count = |run: &str| sample("", run, &[helper]).problems(&uncalled).len();
        assert_eq!(count("true"), 0);
        assert_eq!(count("bash tools/ci/x/a.sh"), 1);
        assert_eq!(sample("", "true", &[]).problems(&uncalled).len(), 1);
    }
}
