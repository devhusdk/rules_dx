use std::path::Path;

use alloc::collections::BTreeSet;
use dx_path::state::SCOPED_SOURCES;
use dx_process::SettinglessVerb;
use serde::Deserialize;

use super::classify::normalize_rel;
use super::graph_cache::GraphCache;
use super::packages::PackageCache;
use super::query::run_partial_query_file;
use super::{QueryFailure, QueryRunner, ResolveError, RuleGraph, parse_owners, quote_set};
use core::slice;

const EVERYTHING: &str = "//...";

const SOURCES_LABEL: &str = "scoped sources";

const FORWARDING_CLASSES: [&str; 3] = ["alias", "filegroup", "genrule"];

const FORWARDING_KINDS: &str = "^(alias|filegroup|genrule) rule$";

const INPUT_FLAGS: [&str; 6] = [
    "--output=streamed_jsonproto",
    "--aspect_deps=off",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--proto:output_rule_attrs=",
];

#[must_use]
#[inline]
pub fn bound_config_files(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Vec<String> {
    if scopes.iter().any(|scope| scope == EVERYTHING) {
        return Vec::new();
    }
    let mut packages = PackageCache::default();
    let files: Vec<(&String, String)> = scopes
        .iter()
        .filter(|scope| !scope.starts_with("//") && !scope.starts_with('@'))
        .filter_map(|scope| {
            let rel = normalize_rel(scope).ok()?;
            workspace.join(&rel).is_file().then_some((rel, scope))
        })
        .filter_map(|(rel, scope)| {
            let label = packages.file_label(workspace, &rel, scope).ok()?;
            Some((scope, label))
        })
        .collect();
    if files.is_empty() {
        return Vec::new();
    }
    let Ok(flagged) = dx_adopt::bazelrc_flag_targets(workspace) else {
        return Vec::new();
    };
    if flagged.is_empty() {
        return Vec::new();
    }
    let mut graph: Option<RuleGraph> = None;
    let mut bound = Vec::new();
    for (scope, label) in files {
        let is_bound = if flagged.contains(&label) {
            true
        } else {
            if graph.is_none() {
                match RuleGraph::load_main(workspace, runner, startup_options) {
                    Ok(loaded) => graph = Some(loaded),
                    Err(_) => return Vec::new(),
                }
            }
            graph.as_ref().is_some_and(|loaded| {
                loaded
                    .reached_rules(slice::from_ref(&label))
                    .iter()
                    .any(|rule| flagged.contains(rule))
            })
        };
        if is_bound {
            bound.push(scope.clone());
        }
    }
    bound
}

#[inline]
pub fn with_source_labels(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Vec<String>, ResolveError> {
    if scopes.is_empty() || scopes.iter().any(|scope| scope == EVERYTHING) {
        return Ok(scopes.to_vec());
    }
    let mut key = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    key.push(format!("{SOURCES_LABEL}: set({})", quote_set(scopes)));
    let cache = GraphCache::new(workspace, SCOPED_SOURCES, &key);
    let sources = if let Some(stdout) = cache.read() {
        parse_owners(&stdout, SOURCES_LABEL)?
    } else {
        let (sources, complete) = scoped_sources(scopes, workspace, runner, startup_options)?;
        if complete {
            cache.write(sources.join("\n").as_bytes());
        }
        sources
    };
    let mut widened = scopes.to_vec();
    widened.extend(sources);
    widened.sort();
    widened.dedup();
    Ok(widened)
}

fn scoped_sources(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<(Vec<String>, bool), ResolveError> {
    let query = |expression: String| {
        run_partial_query_file(
            &expression,
            &INPUT_FLAGS,
            SOURCES_LABEL,
            workspace,
            runner,
            startup_options,
        )
    };
    let mut complete = true;
    let mut found = Inputs::default();
    let in_scope = query(format!("set({})", quote_set(scopes)))?;
    complete &= in_scope.code == Some(0i32);
    found.add(&in_scope.stdout)?;
    let outside: Vec<String> = found.direct.difference(&found.known).cloned().collect();
    if !outside.is_empty() {
        let forwarding = query(format!(
            "kind('{FORWARDING_KINDS}', set({}))",
            quote_set(&outside)
        ))?;
        complete &= forwarding.code == Some(0i32);
        found.add(&forwarding.stdout)?;
    }
    let unknown: Vec<String> = found
        .direct
        .union(&found.forwarded)
        .filter(|label| !found.known.contains(*label))
        .cloned()
        .collect();
    let mut sources: BTreeSet<String> = found.sources;
    if !unknown.is_empty() {
        let classified = run_partial_query_file(
            &format!("kind('source file', set({}))", quote_set(&unknown)),
            &[],
            SOURCES_LABEL,
            workspace,
            runner,
            startup_options,
        )?;
        complete &= classified.code == Some(0i32);
        sources.extend(
            parse_owners(&classified.stdout, SOURCES_LABEL)?
                .into_iter()
                .filter(|label| is_local(label)),
        );
    }
    Ok((sources.into_iter().collect(), complete))
}

fn is_local(label: &str) -> bool {
    label.starts_with("//")
}

#[derive(Debug, Default)]
struct Inputs {
    direct: BTreeSet<String>,
    forwarded: BTreeSet<String>,
    known: BTreeSet<String>,
    sources: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    generated_file: Option<Named>,
    rule: Option<RuleRecord>,
    source_file: Option<Named>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuleRecord {
    name: String,
    rule_class: String,
    #[serde(default)]
    rule_input: Vec<String>,
}

impl Inputs {
    fn add(&mut self, stdout: &[u8]) -> Result<(), ResolveError> {
        let malformed =
            |detail: String| ResolveError::query(SOURCES_LABEL, QueryFailure::Output { detail });
        let text = core::str::from_utf8(stdout)
            .map_err(|error| malformed(format!("query output is not UTF-8: {error}")))?;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let target: Target = serde_json::from_str(line).map_err(|error| {
                malformed(format!("query output is not a target record: {error}"))
            })?;
            if let Some(rule) = target.rule {
                let local = rule.rule_input.into_iter().filter(|input| is_local(input));
                if FORWARDING_CLASSES.contains(&rule.rule_class.as_str()) {
                    let local: Vec<String> = local.collect();
                    self.forwarded.extend(local.iter().cloned());
                    self.direct.extend(local);
                } else {
                    self.direct.extend(local);
                }
                let _known = self.known.insert(rule.name);
            } else if let Some(file) = target.source_file {
                if is_local(&file.name) {
                    let _source = self.sources.insert(file.name.clone());
                }
                let _known = self.known.insert(file.name);
            } else if let Some(file) = target.generated_file {
                let _known = self.known.insert(file.name);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::types::KEEP_GOING_PARTIAL;
    use crate::resolve::{FakeQuery, NeverQuery, QueryResult};
    use dx_test_scratch::write;
    use dx_testing::cli::{graph_rule, strings};

    fn workspace(scratch: &Path) {
        write(scratch, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            scratch,
            ".bazelrc",
            "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\nbuild --@rules_dx//:policy=//.dx:policy\n",
        )
        .unwrap();
        write(scratch, "tools/workspace/BUILD.bazel", "").unwrap();
        write(scratch, "tools/workspace/clippy.toml", "").unwrap();
        write(scratch, ".dx/BUILD.bazel", "").unwrap();
        write(scratch, ".dx/ruff.toml", "").unwrap();
        write(scratch, "pkg/BUILD.bazel", "").unwrap();
        write(scratch, "pkg/a.py", "").unwrap();
    }

    #[test]
    fn flagged_file_is_bound_and_scope_is_kept() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-direct-");
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(
                &strings(&["pkg", "tools/workspace/clippy.toml"]),
                root,
                &NeverQuery,
                &[]
            ),
            strings(&["tools/workspace/clippy.toml"])
        );
    }

    #[test]
    fn file_reaching_a_flagged_target_is_bound() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-chain-");
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::graph(&[
            graph_rule("//.dx:ruff", &["//.dx:ruff.toml"], &[]),
            graph_rule("//.dx:policy", &["//.dx:ruff"], &[]),
        ])]);
        assert_eq!(
            bound_config_files(&strings(&[".dx/ruff.toml"]), root, &query, &[]),
            strings(&[".dx/ruff.toml"])
        );
    }

    #[test]
    fn ordinary_file_is_not_bound() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-plain-");
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::graph(&[graph_rule(
            "//pkg:a",
            &["//pkg:a.py"],
            &[],
        )])]);
        assert_eq!(
            bound_config_files(&strings(&["pkg/a.py"]), root, &query, &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn workspace_without_bazelrc_binds_nothing() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-none-");
        let root = scratch.path();
        write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(root, "pkg/BUILD.bazel", "").unwrap();
        write(root, "pkg/a.py", "").unwrap();
        assert_eq!(
            bound_config_files(&strings(&["pkg/a.py"]), root, &NeverQuery, &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn mixed_scopes_report_only_the_bound_files_in_order() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-mixed-");
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::graph(&[graph_rule(
            "//pkg:a",
            &["//pkg:a.py"],
            &[],
        )])]);
        assert_eq!(
            bound_config_files(
                &strings(&["pkg/a.py", "tools/workspace/clippy.toml", "pkg"]),
                root,
                &query,
                &[]
            ),
            strings(&["tools/workspace/clippy.toml"])
        );
    }

    fn rule(name: &str, class: &str, inputs: &[&str]) -> String {
        serde_json::json!({
            "type": "RULE",
            "rule": {"name": name, "ruleClass": class, "ruleInput": inputs},
        })
        .to_string()
    }

    fn source(name: &str) -> String {
        serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": name}}).to_string()
    }

    #[test]
    fn scoped_sources_follow_local_inputs_without_loading_external_packages() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-sources-");
        let root = scratch.path();
        workspace(root);
        let scoped = [
            rule(
                "//app:lib",
                "rust_library",
                &["//app:lib.rs", "//shared:files", "//app:gen", "@ext//:x"],
            ),
            rule(
                "//app:tool",
                "alias",
                &[
                    "//app:linux_arm64",
                    "@tool_macos//:bin",
                    "@tool_linux//:bin",
                ],
            ),
            rule("//app:gen", "genrule", &["//app:gen.in", "@gen//:y"]),
        ]
        .join("\n");
        let forwarding = rule(
            "//shared:files",
            "filegroup",
            &["//shared:a.json", "@other//:z"],
        );
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&scoped),
            FakeQuery::ok(&forwarding),
            FakeQuery::ok("//app:gen.in\n//app:lib.rs\n//shared:a.json\n"),
        ]);
        let widened =
            with_source_labels(&strings(&["//app/..."]), root, &query, &[]).expect("sources");
        assert_eq!(
            widened,
            strings(&[
                "//app/...",
                "//app:gen.in",
                "//app:lib.rs",
                "//shared:a.json"
            ])
        );
        let expressions = query.expressions();
        assert_eq!(
            expressions,
            strings(&[
                "set(\"//app/...\")",
                "kind('^(alias|filegroup|genrule) rule$', set(\"//app:gen.in\" \"//app:lib.rs\" \"//app:linux_arm64\" \"//shared:files\"))",
                "kind('source file', set(\"//app:gen.in\" \"//app:lib.rs\" \"//app:linux_arm64\" \"//shared:a.json\"))",
            ])
        );
        let calls = query.calls();
        for (argv, _) in &calls[..2] {
            assert!(
                argv.contains(&"--output=streamed_jsonproto".to_owned()),
                "{argv:?}"
            );
            assert!(argv.contains(&"--aspect_deps=off".to_owned()), "{argv:?}");
        }
        assert!(
            !calls[2].0.iter().any(|arg| arg.starts_with("--output=")),
            "{:?}",
            calls[2].0
        );
        let cached = with_source_labels(&strings(&["//app/..."]), root, &NeverQuery, &[])
            .expect("cached sources");
        assert_eq!(cached, widened);
    }

    #[test]
    fn scoped_sources_of_scoped_files_need_no_classification() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-files-");
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::ok(&source("//pkg:a.py"))]);
        assert_eq!(
            with_source_labels(&strings(&["//pkg:a.py"]), root, &query, &[]).expect("sources"),
            strings(&["//pkg:a.py"])
        );
        assert_eq!(query.expressions(), strings(&["set(\"//pkg:a.py\")"]));
    }

    #[test]
    fn partial_scoped_sources_are_used_but_not_cached() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-partial-");
        let root = scratch.path();
        workspace(root);
        let partial = QueryResult {
            code: Some(KEEP_GOING_PARTIAL),
            stdout: rule("//pkg:lib", "py_library", &["//pkg:a.py"]).into_bytes(),
            stderr: b"ERROR: no such package 'broken'\n".to_vec(),
        };
        let query = FakeQuery::new(vec![
            partial,
            FakeQuery::ok(""),
            FakeQuery::ok("//pkg:a.py\n"),
        ]);
        assert_eq!(
            with_source_labels(&strings(&["//pkg/..."]), root, &query, &[]).expect("sources"),
            strings(&["//pkg/...", "//pkg:a.py"])
        );
        let rerun = FakeQuery::new(vec![
            FakeQuery::ok(&rule("//pkg:lib", "py_library", &["//pkg:a.py"])),
            FakeQuery::ok(""),
            FakeQuery::ok("//pkg:a.py\n"),
        ]);
        assert_eq!(
            with_source_labels(&strings(&["//pkg/..."]), root, &rerun, &[]).expect("rerun"),
            strings(&["//pkg/...", "//pkg:a.py"])
        );
        assert_eq!(rerun.calls().len(), 3);
    }

    #[test]
    fn everything_scope_binds_nothing() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-all-");
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(
                &strings(&["//...", "tools/workspace/clippy.toml"]),
                root,
                &NeverQuery,
                &[]
            ),
            Vec::<String>::new()
        );
    }
}
