use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::label::Label;
use serde::Deserialize;

use super::classify::normalize_rel;
use super::packages::PackageCache;
use super::query::run_partial_query_file;
use super::{
    QueryFailure, QueryResult, QueryRunner, ResolveError, RuleGraph, parse_owners, quote_set,
};
use core::slice;

const EVERYTHING: &str = "//...";

const SOURCES_LABEL: &str = "scoped sources";

const WILDCARDS: [&str; 3] = ["all", "*", "all-targets"];

const FORWARDING_CLASSES: [&str; 3] = ["alias", "filegroup", "genrule"];

const FORWARDING_KINDS: &str = "^(alias|filegroup|genrule) rule$";

const EXPANDING_CLASSES: [&str; 2] = ["alias", "test_suite"];

const PASSING_CLASSES: [&str; 2] = ["alias", "filegroup"];

const DATA_ATTRIBUTES: [&str; 2] = ["compile_data", "data"];

const SELECTABLE_LABEL: &str = "LABEL";

const INPUT_FLAGS: [&str; 5] = [
    "--output=streamed_jsonproto",
    "--aspect_deps=off",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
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

#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Widened {
    pub owned_files: Option<Vec<String>>,
    pub rule_kinds: Option<BTreeSet<String>>,
    pub scopes: Vec<String>,
    pub settled: bool,
}

impl Widened {
    #[inline]
    #[must_use]
    pub fn rule_kind_marks(&self) -> Vec<String> {
        let mut marks = dx_families::rule_kind_marks();
        if let Some(kinds) = &self.rule_kinds {
            marks.retain(|mark| {
                kinds
                    .iter()
                    .any(|kind| *mark == dx_families::rule_kind_mark(kind))
            });
        }
        marks
    }
}

#[derive(Debug, Clone, Default)]
struct Scoped {
    kinds: Option<BTreeSet<String>>,
    owned: Option<BTreeSet<String>>,
    sources: BTreeSet<String>,
}

impl Scoped {
    fn add(&mut self, other: &Self) {
        self.sources.extend(other.sources.iter().cloned());
        merge(&mut self.kinds, other.kinds.as_ref());
        merge(&mut self.owned, other.owned.as_ref());
    }
}

fn merge(known: &mut Option<BTreeSet<String>>, more: Option<&BTreeSet<String>>) {
    match (known.as_mut(), more) {
        (Some(set), Some(more)) => set.extend(more.iter().cloned()),
        (_, _) => *known = None,
    }
}

#[derive(Debug, Default)]
pub struct ScopedSources {
    patterns: BTreeMap<String, Scoped>,
    targets: BTreeMap<String, Scoped>,
}

impl ScopedSources {
    #[inline]
    pub fn widen(
        &mut self,
        scopes: &[String],
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Widened, ResolveError> {
        if scopes.is_empty() || scopes.iter().any(|scope| scope == EVERYTHING) {
            return Ok(Widened {
                owned_files: None,
                rule_kinds: None,
                scopes: scopes.to_vec(),
                settled: true,
            });
        }
        let unique: BTreeSet<String> = scopes.iter().cloned().collect();
        let (targets, patterns): (Vec<String>, Vec<String>) = unique
            .iter()
            .cloned()
            .partition(|scope| names_one_target(scope));
        let mut widened = Scoped {
            kinds: Some(BTreeSet::new()),
            owned: Some(BTreeSet::new()),
            sources: unique,
        };
        let mut settled = true;
        if !patterns.is_empty() {
            let group = patterns.join("\n");
            if let Some(known) = self.patterns.get(&group) {
                widened.add(known);
            } else {
                let found = scoped_sources(&patterns, workspace, runner, startup_options)?;
                settled &= found.settled();
                widened.add(&found.scoped());
                self.record(Some(group), found);
            }
        }
        let missing: Vec<String> = targets
            .into_iter()
            .filter(|target| match self.targets.get(target) {
                Some(known) => {
                    widened.add(known);
                    false
                }
                None => true,
            })
            .collect();
        if !missing.is_empty() {
            let found = scoped_sources(&missing, workspace, runner, startup_options)?;
            settled &= found.settled();
            widened.add(&found.scoped());
            self.record(None, found);
        }
        Ok(Widened {
            owned_files: widened.owned.map(|owned| {
                owned
                    .iter()
                    .filter_map(|label| Label::parse(label))
                    .map(|label| label.file_path())
                    .collect()
            }),
            rule_kinds: widened.kinds,
            scopes: widened.sources.into_iter().collect(),
            settled,
        })
    }

    fn record(&mut self, group: Option<String>, found: Found) {
        if !found.resolved {
            return;
        }
        if let Some(group) = group.filter(|_| found.loaded) {
            drop(self.patterns.insert(group, found.scoped()));
        }
        self.targets.extend(found.targets);
    }
}

pub(crate) fn names_one_target(scope: &str) -> bool {
    scope.strip_prefix("//").is_some_and(|label| {
        label
            .rsplit_once(':')
            .is_some_and(|(package, name)| !package.ends_with("...") && !WILDCARDS.contains(&name))
    })
}

#[derive(Debug, Default)]
struct Found {
    loaded: bool,
    resolved: bool,
    targets: BTreeMap<String, Scoped>,
}

impl Found {
    const fn settled(&self) -> bool {
        self.loaded && self.resolved
    }

    fn scoped(&self) -> Scoped {
        let mut all = Scoped {
            kinds: self.loaded.then(BTreeSet::new),
            owned: self.loaded.then(BTreeSet::new),
            sources: BTreeSet::new(),
        };
        for scoped in self.targets.values() {
            all.add(scoped);
        }
        all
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
    let (mut graph, mut resolved) = expansions(Records::parse(&in_scope.stdout)?, &query)?;
    let mut sources: BTreeSet<String> = graph
        .iter()
        .flat_map(|records| records.sources.iter().cloned())
        .collect();
    let mut pending = unknown_inputs(&graph, graph.iter().flat_map(Records::inputs));
    let mut probed = BTreeSet::new();
    let mut classified = BTreeSet::new();
    while !pending.is_empty() {
        let found = query(format!(
            "kind('{FORWARDING_KINDS}', set({}))",
            quote_set(&pending)
        ))?;
        resolved &= found.code == Some(0i32);
        let forwarding = Records::parse(&found.stdout)?;
        probed.extend(pending.iter().cloned());
        graph.push(forwarding);
        let unknown: Vec<String> = unknown_inputs(
            &graph,
            pending
                .iter()
                .chain(graph.last().into_iter().flat_map(Records::inputs)),
        )
        .into_iter()
        .filter(|label| !classified.contains(label))
        .collect();
        classified.extend(unknown.iter().cloned());
        if !unknown.is_empty() {
            let classes = run_partial_query_file(
                &format!("kind('source file', set({}))", quote_set(&unknown)),
                &[],
                SOURCES_LABEL,
                workspace,
                runner,
                startup_options,
            )?;
            resolved &= classes.code == Some(0i32);
            sources.extend(
                parse_owners(&classes.stdout, SOURCES_LABEL)?
                    .into_iter()
                    .filter(|label| is_local(label)),
            );
        }
        pending = unknown_inputs(&graph, graph.last().into_iter().flat_map(Records::inputs))
            .into_iter()
            .filter(|label| !sources.contains(label) && !probed.contains(label))
            .collect();
    }
    let known: Vec<&Records> = graph.iter().collect();
    let targets = graph
        .first()
        .into_iter()
        .flat_map(|direct| &direct.names)
        .map(|name| {
            (
                name.clone(),
                Scoped {
                    kinds: kinds_of(name, &known, &sources, &mut BTreeSet::new()),
                    owned: resolved
                        .then(|| owned_of(name, &known, &sources, &mut BTreeSet::new()))
                        .flatten(),
                    sources: sources_of(name, &known, &sources),
                },
            )
        })
        .collect();
    Ok(Found {
        loaded,
        resolved,
        targets,
    })
}

fn unknown_inputs<'label>(
    graph: &[Records],
    inputs: impl Iterator<Item = &'label String>,
) -> Vec<String> {
    inputs
        .filter(|label| !graph.iter().any(|records| records.contains(label)))
        .cloned()
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect()
}

fn expansions(
    direct: Records,
    query: &dyn Fn(String) -> Result<QueryResult, ResolveError>,
) -> Result<(Vec<Records>, bool), ResolveError> {
    let mut graph = vec![direct];
    let mut asked = BTreeSet::new();
    let mut complete = true;
    loop {
        let pending: Vec<String> = graph
            .iter()
            .flat_map(|records| records.expanded().chain(records.edges.values().flatten()))
            .filter(|label| {
                !asked.contains(*label) && !graph.iter().any(|records| records.contains(label))
            })
            .cloned()
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect();
        if pending.is_empty() {
            return Ok((graph, complete));
        }
        let found = query(format!("set({})", quote_set(&pending)))?;
        complete &= found.code == Some(0i32);
        graph.push(Records::parse(&found.stdout)?);
        asked.extend(pending);
    }
}

fn kinds_of(
    name: &str,
    known: &[&Records],
    sources: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
) -> Option<BTreeSet<String>> {
    if sources.contains(name) {
        return Some(BTreeSet::new());
    }
    let records = known.iter().find(|records| records.contains(name))?;
    let Some(class) = records.classes.get(name) else {
        return Some(BTreeSet::new());
    };
    let mut kinds = BTreeSet::from([class.clone()]);
    if !EXPANDING_CLASSES.contains(&class.as_str()) || !seen.insert(name.to_owned()) {
        return Some(kinds);
    }
    if records.opaque.contains(name) {
        return None;
    }
    for input in records.rules.get(name).into_iter().flatten() {
        kinds.extend(kinds_of(input, known, sources, seen)?);
    }
    Some(kinds)
}

fn owned_of(
    name: &str,
    known: &[&Records],
    sources: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
) -> Option<BTreeSet<String>> {
    if sources.contains(name) {
        return Some(BTreeSet::from([name.to_owned()]));
    }
    let records = known.iter().find(|records| records.contains(name))?;
    let Some(class) = records.classes.get(name) else {
        return Some(BTreeSet::new());
    };
    if !seen.insert(name.to_owned()) {
        return Some(BTreeSet::new());
    }
    if EXPANDING_CLASSES.contains(&class.as_str()) {
        if records.opaque.contains(name) {
            return None;
        }
        let mut owned = BTreeSet::new();
        for input in records.rules.get(name).into_iter().flatten() {
            owned.extend(owned_of(input, known, sources, seen)?);
        }
        return Some(owned);
    }
    if FORWARDING_CLASSES.contains(&class.as_str()) {
        return Some(BTreeSet::new());
    }
    let mut owned = BTreeSet::new();
    let mut passed = BTreeSet::new();
    let mut holders = vec![name];
    while let Some(holder) = holders.pop() {
        let inputs = known
            .iter()
            .filter(|holding| holding.contains(holder))
            .flat_map(|holding| holding.taken(holder));
        for input in inputs {
            if sources.contains(input) {
                let _owned = owned.insert(input.clone());
            } else if known.iter().any(|holding| holding.passes(input)) && passed.insert(input) {
                holders.push(input);
            }
        }
    }
    for edge in records.edges.get(name).into_iter().flatten() {
        owned.extend(owned_of(edge, known, sources, seen)?);
    }
    Some(owned)
}

fn sources_of(name: &str, known: &[&Records], sources: &BTreeSet<String>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    if sources.contains(name) {
        let _own = found.insert(name.to_owned());
    }
    let inputs = known
        .iter()
        .filter_map(|records| records.rules.get(name))
        .flatten();
    for input in inputs {
        if sources.contains(input) {
            let _source = found.insert(input.clone());
        }
        let forwarded = known
            .iter()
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

fn is_local(label: &str) -> bool {
    label.starts_with("//")
}

#[derive(Debug, Default)]
struct Records {
    classes: BTreeMap<String, String>,
    data_only: BTreeMap<String, BTreeSet<String>>,
    edges: BTreeMap<String, BTreeSet<String>>,
    forwarding: BTreeSet<String>,
    names: BTreeSet<String>,
    opaque: BTreeSet<String>,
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
    #[serde(default)]
    attribute: Vec<Attribute>,
    name: String,
    rule_class: String,
    #[serde(default)]
    rule_input: Vec<String>,
}

#[derive(Deserialize)]
struct Attribute {
    #[serde(rename = "type")]
    kind: String,
    name: String,
    #[serde(flatten)]
    value: BTreeMap<String, serde_json::Value>,
}

impl Attribute {
    fn strings(&self) -> BTreeSet<&str> {
        let mut found = BTreeSet::new();
        let mut pending: Vec<&serde_json::Value> = self.value.values().collect();
        while let Some(value) = pending.pop() {
            match value {
                serde_json::Value::String(text) => {
                    let _string = found.insert(text.as_str());
                }
                serde_json::Value::Array(items) => pending.extend(items),
                serde_json::Value::Object(fields) => pending.extend(fields.values()),
                serde_json::Value::Null
                | serde_json::Value::Bool(_)
                | serde_json::Value::Number(_) => {}
            }
        }
        found
    }
}

fn data_only(attributes: &[Attribute]) -> BTreeSet<String> {
    let mut data = BTreeSet::new();
    let mut named = BTreeSet::new();
    for attribute in attributes {
        let strings = attribute.strings();
        if DATA_ATTRIBUTES.contains(&attribute.name.as_str()) {
            data.extend(strings);
        } else if attribute.kind == SELECTABLE_LABEL && strings.is_empty() {
            return BTreeSet::new();
        } else {
            named.extend(strings);
        }
    }
    data.difference(&named)
        .filter(|label| is_local(label))
        .map(|label| (*label).to_owned())
        .collect()
}

fn followed(attributes: &[Attribute]) -> BTreeSet<String> {
    attributes
        .iter()
        .filter(|attribute| dx_families::core_attr_aspects().contains(&attribute.name))
        .flat_map(Attribute::strings)
        .filter(|label| is_local(label))
        .map(str::to_owned)
        .collect()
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
                if EXPANDING_CLASSES.contains(&rule.rule_class.as_str())
                    && rule.rule_input.is_empty()
                {
                    let _opaque = records.opaque.insert(rule.name.clone());
                }
                let data = data_only(&rule.attribute);
                if !data.is_empty() {
                    drop(records.data_only.insert(rule.name.clone(), data));
                }
                let edges = followed(&rule.attribute);
                if !edges.is_empty() {
                    drop(records.edges.insert(rule.name.clone(), edges));
                }
                let local = rule
                    .rule_input
                    .into_iter()
                    .filter(|input| is_local(input))
                    .collect();
                let _named = records.names.insert(rule.name.clone());
                drop(records.classes.insert(rule.name.clone(), rule.rule_class));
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

    fn expanded(&self) -> impl Iterator<Item = &String> {
        self.classes
            .iter()
            .filter(|(_, class)| EXPANDING_CLASSES.contains(&class.as_str()))
            .filter_map(|(name, _)| self.rules.get(name))
            .flatten()
    }

    fn inputs(&self) -> impl Iterator<Item = &String> {
        self.rules.values().flatten()
    }

    fn passes(&self, label: &str) -> bool {
        self.classes
            .get(label)
            .is_some_and(|class| PASSING_CLASSES.contains(&class.as_str()))
    }

    fn taken<'records>(
        &'records self,
        name: &'records str,
    ) -> impl Iterator<Item = &'records String> {
        let data = self.data_only.get(name);
        self.rules
            .get(name)
            .into_iter()
            .flatten()
            .filter(move |input| !data.is_some_and(|data| data.contains(*input)))
    }
}

#[cfg(test)]
#[path = "config_scope_tests.rs"]
mod source_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::types::KEEP_GOING_PARTIAL;
    use crate::resolve::{FakeQuery, NeverQuery};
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
            FakeQuery::ok(&rule("//app:linux_arm64", "native_binary", &[])),
            FakeQuery::ok(&forwarding),
            FakeQuery::ok("//app:gen.in\n//app:lib.rs\n//shared:a.json\n"),
        ]);
        let widened = ScopedSources::default()
            .widen(&strings(&["//app/..."]), root, &query, &[])
            .expect("sources")
            .scopes;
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
                "set(\"//app:linux_arm64\")",
                "kind('^(alias|filegroup|genrule) rule$', set(\"//app:gen.in\" \"//app:lib.rs\" \"//shared:files\"))",
                "kind('source file', set(\"//app:gen.in\" \"//app:lib.rs\" \"//shared:a.json\"))",
            ])
        );
        let calls = query.calls();
        for (argv, _) in &calls[..3] {
            assert!(
                argv.contains(&"--output=streamed_jsonproto".to_owned()),
                "{argv:?}"
            );
            assert!(argv.contains(&"--aspect_deps=off".to_owned()), "{argv:?}");
        }
        assert!(
            !calls[3].0.iter().any(|arg| arg.starts_with("--output=")),
            "{:?}",
            calls[3].0
        );
    }

    #[test]
    fn scoped_sources_of_scoped_files_need_no_classification() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-files-");
        let root = scratch.path();
        workspace(root);
        let query = FakeQuery::new(vec![FakeQuery::ok(&source("//pkg:a.py"))]);
        assert_eq!(
            ScopedSources::default()
                .widen(&strings(&["//pkg:a.py"]), root, &query, &[])
                .expect("sources")
                .scopes,
            strings(&["//pkg:a.py"])
        );
        assert_eq!(query.expressions(), strings(&["set(\"//pkg:a.py\")"]));
    }

    #[test]
    fn partial_scoped_sources_are_used_and_each_run_asks_bazel_again() {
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
        let widened = ScopedSources::default()
            .widen(&strings(&["//pkg/..."]), root, &query, &[])
            .expect("sources");
        assert_eq!(widened.scopes, strings(&["//pkg/...", "//pkg:a.py"]));
        assert!(!widened.settled);
        let rerun = FakeQuery::new(vec![
            FakeQuery::ok(&rule("//pkg:lib", "py_library", &["//pkg:a.py"])),
            FakeQuery::ok(""),
            FakeQuery::ok("//pkg:a.py\n"),
        ]);
        let complete = ScopedSources::default()
            .widen(&strings(&["//pkg/..."]), root, &rerun, &[])
            .expect("rerun");
        assert_eq!(complete.scopes, strings(&["//pkg/...", "//pkg:a.py"]));
        assert!(complete.settled);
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
