use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::state::SCOPED_SOURCE_TABLE;
use dx_process::SettinglessVerb;
use serde::{Deserialize, Serialize};

use super::classify::normalize_rel;
use super::graph_cache::GraphCache;
use super::packages::PackageCache;
use super::query::run_partial_query_file;
use super::{QueryFailure, QueryRunner, ResolveError, RuleGraph, parse_owners, quote_set};
use core::slice;

const EVERYTHING: &str = "//...";

const SOURCES_LABEL: &str = "scoped sources";

const TABLE_LABEL: &str = "scoped sources of each target";

const WILDCARDS: [&str; 3] = ["all", "*", "all-targets"];

static TABLES: LazyLock<Mutex<HashMap<PathBuf, (String, SourceTable)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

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
    let unique: BTreeSet<String> = scopes.iter().cloned().collect();
    let (targets, patterns): (Vec<String>, Vec<String>) = unique
        .iter()
        .cloned()
        .partition(|scope| names_one_target(scope));
    let memo = Memo::open(workspace, startup_options);
    let mut widened = unique;
    let mut fresh = Vec::new();
    if !patterns.is_empty() {
        let group = patterns.join("\n");
        if let Some(sources) = memo.pattern(&group) {
            widened.extend(sources);
        } else {
            let found = scoped_sources(&patterns, workspace, runner, startup_options)?;
            widened.extend(found.sources());
            fresh.push((Some(group), found));
        }
    }
    let missing = memo.targets(&targets, &mut widened);
    if !missing.is_empty() {
        let found = scoped_sources(&missing, workspace, runner, startup_options)?;
        widened.extend(found.sources());
        fresh.push((None, found));
    }
    memo.record(fresh);
    Ok(widened.into_iter().collect())
}

fn names_one_target(scope: &str) -> bool {
    scope.strip_prefix("//").is_some_and(|label| {
        label
            .rsplit_once(':')
            .is_some_and(|(package, name)| !package.ends_with("...") && !WILDCARDS.contains(&name))
    })
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct SourceTable {
    patterns: BTreeMap<String, BTreeSet<String>>,
    targets: BTreeMap<String, BTreeSet<String>>,
}

struct Memo<'scope> {
    cache: GraphCache,
    startup_options: &'scope [String],
    workspace: &'scope Path,
}

impl<'scope> Memo<'scope> {
    fn open(workspace: &'scope Path, startup_options: &'scope [String]) -> Self {
        Self {
            cache: table_cache(workspace, startup_options),
            startup_options,
            workspace,
        }
    }

    fn with_table<R>(&self, read: impl FnOnce(&mut SourceTable) -> R) -> Option<R> {
        let key = self.cache.key()?;
        let mut tables = TABLES.lock().unwrap_or_else(PoisonError::into_inner);
        let held = tables
            .entry(self.workspace.to_path_buf())
            .or_insert_with(|| (String::new(), SourceTable::default()));
        if held.0 != key {
            let stored = self
                .cache
                .read()
                .and_then(|body| serde_json::from_slice(&body).ok());
            *held = (key.to_owned(), stored.unwrap_or_default());
        }
        Some(read(&mut held.1))
    }

    fn pattern(&self, group: &str) -> Option<BTreeSet<String>> {
        self.with_table(|table| table.patterns.get(group).cloned())
            .flatten()
    }

    fn targets(&self, targets: &[String], widened: &mut BTreeSet<String>) -> Vec<String> {
        self.with_table(|table| {
            let mut missing = Vec::new();
            for target in targets {
                match table.targets.get(target) {
                    Some(sources) => widened.extend(sources.iter().cloned()),
                    None => missing.push(target.clone()),
                }
            }
            missing
        })
        .unwrap_or_else(|| targets.to_vec())
    }

    fn record(&self, fresh: Vec<(Option<String>, Found)>) {
        let resolved: Vec<(Option<String>, Found)> = fresh
            .into_iter()
            .filter(|(_, found)| found.resolved)
            .collect();
        if resolved.is_empty() {
            return;
        }
        let after = table_cache(self.workspace, self.startup_options);
        if after.key() != self.cache.key() {
            return;
        }
        let body = self.with_table(|table| {
            for (group, found) in resolved {
                if let Some(group) = group.filter(|_| found.loaded) {
                    drop(table.patterns.insert(group, found.sources()));
                }
                table.targets.extend(found.targets);
            }
            serde_json::to_vec(table).ok()
        });
        if let Some(body) = body.flatten() {
            self.cache.write(&body);
        }
    }
}

fn table_cache(workspace: &Path, startup_options: &[String]) -> GraphCache {
    let mut key = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    key.push(TABLE_LABEL.to_owned());
    GraphCache::new(workspace, SCOPED_SOURCE_TABLE, &key)
}

#[derive(Debug, Default)]
struct Found {
    loaded: bool,
    resolved: bool,
    targets: BTreeMap<String, BTreeSet<String>>,
}

impl Found {
    fn sources(&self) -> BTreeSet<String> {
        self.targets.values().flatten().cloned().collect()
    }
}

fn scoped_sources(
    scopes: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Found, ResolveError> {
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
    let in_scope = query(format!("set({})", quote_set(scopes)))?;
    let loaded = in_scope.code == Some(0i32);
    let mut resolved = true;
    let direct = Records::parse(&in_scope.stdout)?;
    let outside: Vec<String> = direct
        .inputs()
        .filter(|label| !direct.contains(label))
        .cloned()
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    let forwarding = if outside.is_empty() {
        Records::default()
    } else {
        let found = query(format!(
            "kind('{FORWARDING_KINDS}', set({}))",
            quote_set(&outside)
        ))?;
        resolved &= found.code == Some(0i32);
        Records::parse(&found.stdout)?
    };
    let unknown: Vec<String> = direct
        .inputs()
        .chain(forwarding.inputs())
        .filter(|label| !direct.contains(label) && !forwarding.contains(label))
        .cloned()
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    let mut sources: BTreeSet<String> = direct.sources.clone();
    if !unknown.is_empty() {
        let classified = run_partial_query_file(
            &format!("kind('source file', set({}))", quote_set(&unknown)),
            &[],
            SOURCES_LABEL,
            workspace,
            runner,
            startup_options,
        )?;
        resolved &= classified.code == Some(0i32);
        sources.extend(
            parse_owners(&classified.stdout, SOURCES_LABEL)?
                .into_iter()
                .filter(|label| is_local(label)),
        );
    }
    let targets = direct
        .names
        .iter()
        .map(|name| (name.clone(), direct.sources_of(name, &forwarding, &sources)))
        .collect();
    Ok(Found {
        loaded,
        resolved,
        targets,
    })
}

fn is_local(label: &str) -> bool {
    label.starts_with("//")
}

#[derive(Debug, Default)]
struct Records {
    forwarding: BTreeSet<String>,
    names: BTreeSet<String>,
    rules: BTreeMap<String, Vec<String>>,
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

impl Records {
    fn parse(stdout: &[u8]) -> Result<Self, ResolveError> {
        let malformed =
            |detail: String| ResolveError::query(SOURCES_LABEL, QueryFailure::Output { detail });
        let text = core::str::from_utf8(stdout)
            .map_err(|error| malformed(format!("query output is not UTF-8: {error}")))?;
        let mut records = Self::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let target: Target = serde_json::from_str(line).map_err(|error| {
                malformed(format!("query output is not a target record: {error}"))
            })?;
            if let Some(rule) = target.rule {
                if FORWARDING_CLASSES.contains(&rule.rule_class.as_str()) {
                    let _forwarding = records.forwarding.insert(rule.name.clone());
                }
                let local = rule
                    .rule_input
                    .into_iter()
                    .filter(|input| is_local(input))
                    .collect();
                let _named = records.names.insert(rule.name.clone());
                drop(records.rules.insert(rule.name, local));
            } else if let Some(file) = target.source_file {
                if is_local(&file.name) {
                    let _source = records.sources.insert(file.name.clone());
                }
                let _named = records.names.insert(file.name);
            } else if let Some(file) = target.generated_file {
                let _named = records.names.insert(file.name);
            }
        }
        Ok(records)
    }

    fn contains(&self, label: &str) -> bool {
        self.names.contains(label)
    }

    fn inputs(&self) -> impl Iterator<Item = &String> {
        self.rules.values().flatten()
    }

    fn sources_of(
        &self,
        name: &str,
        forwarding: &Self,
        sources: &BTreeSet<String>,
    ) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        if self.sources.contains(name) {
            let _own = found.insert(name.to_owned());
        }
        for input in self.rules.get(name).into_iter().flatten() {
            if sources.contains(input) {
                let _source = found.insert(input.clone());
            }
            let forwarded = [self, forwarding]
                .into_iter()
                .filter(|records| records.forwarding.contains(input))
                .filter_map(|records| records.rules.get(input));
            found.extend(
                forwarded
                    .flatten()
                    .filter(|label| sources.contains(*label))
                    .cloned(),
            );
        }
        found
    }
}

#[cfg(test)]
#[path = "config_scope_tests.rs"]
mod table_tests;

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
