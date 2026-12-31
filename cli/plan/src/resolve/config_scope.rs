use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};
use core::mem;
use dx_path::label::Label;
use serde::Deserialize;

use super::checks::{Checks, Noted};
use super::classify::normalize_rel;
use super::exclude::covered;
use super::inert::{Inert, RuleFacts, query_inert};
use super::packages::PackageCache;
use super::placed::{Holder, Holders, Placed};
use super::query::{query_without_fetching, run_partial_query_file};
use super::rule_graph::{is_rules_dx_root, packages_expression};
use super::{QueryFailure, QueryRunner, ResolveError, ResolvedScope, quote_set};

pub(super) const EVERYTHING: &str = "//...";

const SOURCES_LABEL: &str = "scoped sources";

const WILDCARDS: [&str; 3] = ["all", "*", "all-targets"];

const RULE_WILDCARDS: [&str; 2] = ["/...", ":all"];

const FORWARDING_CLASSES: [&str; 3] = ["alias", "filegroup", "genrule"];

const EXPANDING_CLASSES: [&str; 2] = ["alias", "test_suite"];

const LOOKAHEAD_DEPTH: u32 = 8;

const PASSING_CLASSES: [&str; 2] = ["alias", "filegroup"];

const DATA_ATTRIBUTES: [&str; 2] = ["compile_data", "data"];

const SELECTABLE_LABEL: &str = "LABEL";

const INPUT_FLAGS: [&str; 6] = [
    "--output=streamed_jsonproto",
    "--proto:rule_classes",
    "--aspect_deps=off",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
];

#[must_use]
#[inline]
pub fn bound_config_files(scopes: &[String], workspace: &Path) -> Vec<String> {
    let mut packages = PackageCache::default();
    let files: Vec<(&String, String)> = file_scopes(scopes, workspace)
        .filter_map(|(rel, scope)| {
            let label = packages.file_label(workspace, &rel, scope).ok()?;
            Some((scope, label))
        })
        .collect();
    if files.is_empty() {
        return Vec::new();
    }
    let Ok(mut bound) = dx_adopt::bazelrc_flag_targets(workspace) else {
        return Vec::new();
    };
    bound.extend(dx_generate::root_config_names().map(|name| format!("//:{name}")));
    files
        .into_iter()
        .filter(|(scope, label)| bound.contains(label) || dx_generate::is_nested_config(scope))
        .map(|(scope, _)| scope.clone())
        .collect()
}

fn file_scopes<'scope>(
    scopes: &'scope [String],
    workspace: &Path,
) -> impl Iterator<Item = (String, &'scope String)> {
    let everything = scopes.iter().any(|scope| scope == EVERYTHING);
    scopes
        .iter()
        .filter(move |scope| !everything && !scope.starts_with("//") && !scope.starts_with('@'))
        .filter_map(|scope| {
            let rel = normalize_rel(scope).ok()?;
            workspace.join(&rel).is_file().then_some((rel, scope))
        })
}

#[must_use]
#[inline]
pub fn named_files(scopes: &[String], workspace: &Path) -> BTreeSet<String> {
    file_scopes(scopes, workspace).map(|(rel, _)| rel).collect()
}

#[must_use]
#[inline]
pub fn unchecked_files(scopes: &[String], workspace: &Path, owned: &[String]) -> Vec<String> {
    file_scopes(scopes, workspace)
        .filter(|(rel, _)| !owned.contains(rel))
        .map(|(_, scope)| scope.clone())
        .collect()
}

#[derive(Debug, Clone, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Widened {
    pub checks: Checks,
    pub inert: Inert,
    pub owned_files: Option<Vec<String>>,
    pub owners: BTreeMap<String, BTreeSet<String>>,
    pub placed: Option<Placed>,
}

type Owned = Option<BTreeSet<String>>;

fn merge(known: &mut Owned, more: Option<&BTreeSet<String>>) {
    match (known.as_mut(), more) {
        (Some(set), Some(more)) => set.extend(more.iter().cloned()),
        (_, _) => *known = None,
    }
}

#[derive(Debug)]
struct Group {
    inert: Inert,
    owned: Owned,
    placed: Placed,
}

#[derive(Debug, Default)]
pub struct ScopedSources {
    checks: Checks,
    patterns: BTreeMap<String, Group>,
    targets: BTreeMap<String, Owned>,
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
            let (named, patterns): (Vec<String>, Vec<String>) = scopes
                .iter()
                .map(|scope| with_target_name(scope))
                .partition(|scope| names_one_target(scope));
            let RuleFacts {
                mut checks,
                inert,
                placed,
            } = query_inert(&patterns, workspace, runner, startup_options)?;
            if !named.is_empty() {
                checks.add(
                    self.widen(&named, workspace, runner, startup_options)?
                        .checks,
                );
            }
            return Ok(Widened {
                checks,
                inert,
                owned_files: None,
                owners: BTreeMap::new(),
                placed: Some(placed),
            });
        }
        let unique: BTreeSet<String> = scopes.iter().map(|scope| with_target_name(scope)).collect();
        let (targets, patterns): (Vec<String>, Vec<String>) = unique
            .iter()
            .cloned()
            .partition(|scope| names_one_target(scope));
        let mut owned = Some(BTreeSet::new());
        let mut inert = Inert::default();
        let mut placed = None;
        let unknown = match self.patterns.get(&patterns.join("\n")) {
            Some(known) => {
                merge(&mut owned, known.owned.as_ref());
                inert.clone_from(&known.inert);
                placed = Some(known.placed.clone());
                Vec::new()
            }
            None => patterns,
        };
        let missing: Vec<String> = targets
            .into_iter()
            .filter(|target| match self.targets.get(target) {
                Some(known) => {
                    merge(&mut owned, known.as_ref());
                    false
                }
                None => true,
            })
            .collect();
        let asked: Vec<String> = unknown.iter().chain(&missing).cloned().collect();
        if !asked.is_empty() {
            let mut found = scoped_sources(&asked, workspace, runner, startup_options)?;
            self.checks.add(mem::take(&mut found.checks));
            merge(&mut owned, found.owned(|_| true).as_ref());
            if !unknown.is_empty() {
                inert.clone_from(&found.inert);
                placed = Some(found.placed.clone());
            }
            self.record(&unknown, &missing, found);
        }
        Ok(Widened {
            checks: self.checks.clone(),
            inert,
            owned_files: owned.map(|owned| file_paths(&owned).collect()),
            owners: self.owners(&unique),
            placed,
        })
    }

    fn owners(&self, scopes: &BTreeSet<String>) -> BTreeMap<String, BTreeSet<String>> {
        let mut owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for target in scopes {
            let owned = self.targets.get(target).into_iter().flatten();
            for file in owned.flat_map(file_paths) {
                let _new = owners.entry(file).or_default().insert(target.clone());
            }
        }
        owners
    }

    fn record(&mut self, patterns: &[String], labels: &[String], found: Found) {
        if !found.resolved {
            return;
        }
        if !patterns.is_empty() && found.placed.complete {
            let group = Group {
                inert: found.inert.clone(),
                owned: found
                    .owned(|name| !labels.contains(name) || found.is_listed(patterns, name)),
                placed: found.placed.clone(),
            };
            drop(self.patterns.insert(patterns.join("\n"), group));
        }
        self.targets.extend(found.targets);
    }
}

fn file_paths(labels: &BTreeSet<String>) -> impl Iterator<Item = String> {
    labels
        .iter()
        .filter_map(|label| Label::parse(label))
        .map(|label| label.file_path())
}

pub(super) fn with_target_name(scope: &str) -> String {
    match Label::parse(scope) {
        Some(label) if !scope.contains(':') && label.name != "..." => {
            format!("{}//{}:{}", label.repo, label.package, label.name)
        }
        _ => scope.to_owned(),
    }
}

pub(super) fn without_file_owners(resolved: &ResolvedScope, scopes: &[String]) -> ResolvedScope {
    let named: BTreeSet<String> = scopes.iter().map(|scope| with_target_name(scope)).collect();
    let mut others = resolved.clone();
    others
        .targets
        .retain(|target| !names_one_target(target) || named.contains(target));
    others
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
    checks: Checks,
    files: BTreeSet<String>,
    inert: Inert,
    loaded: bool,
    placed: Placed,
    resolved: bool,
    targets: BTreeMap<String, Owned>,
}

impl Found {
    fn is_listed(&self, patterns: &[String], name: &str) -> bool {
        let is_file = self.files.contains(name);
        let listing: Vec<String> = patterns
            .iter()
            .filter(|pattern| {
                !is_file || !RULE_WILDCARDS.iter().any(|wild| pattern.ends_with(wild))
            })
            .cloned()
            .collect();
        covered(&listing, name)
    }

    fn owned(&self, is_member: impl Fn(&String) -> bool) -> Owned {
        let mut all = self.loaded.then(BTreeSet::new);
        for (name, owned) in &self.targets {
            if is_member(name) {
                merge(&mut all, owned.as_ref());
            }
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
    let rules_dx_root = is_rules_dx_root(workspace)?;
    let query = |expression: String| -> Result<(bool, Records), ResolveError> {
        let result = run_partial_query_file(
            &expression,
            &INPUT_FLAGS,
            SOURCES_LABEL,
            workspace,
            runner,
            startup_options,
        )?;
        let records = Records::parse(&result.stdout, rules_dx_root)?;
        Ok((result.code == Some(0i32), records))
    };
    let (loaded, in_scope) = query(format!("set({})", quote_set(scopes)))?;
    let mut lookahead: Option<Lookahead> = None;
    let inert = in_scope.inert.clone();
    let named: BTreeSet<String> = scopes
        .iter()
        .filter(|scope| in_scope.contains(scope))
        .cloned()
        .collect();
    let mut members = in_scope.names.clone();
    let mut graph = vec![in_scope];
    let mut asked = BTreeSet::new();
    let mut resolved = true;
    loop {
        let expanding = expand(&graph, &mut members);
        let pending: Vec<String> = expanding
            .into_iter()
            .chain(followed_inputs(&graph, &members))
            .filter(|label| !asked.contains(label))
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect();
        if pending.is_empty() {
            break;
        }
        let held = lookahead
            .get_or_insert_with(|| Lookahead::ask(&pending, workspace, runner, startup_options));
        let (complete, records) = match held.answer(&pending) {
            Some(stdout) => (true, Records::parse(&stdout, rules_dx_root)?),
            None => query(format!("set({})", quote_set(&pending)))?,
        };
        resolved &= complete;
        asked.extend(pending);
        graph.push(records);
    }
    let mut checks = Checks::default();
    let mut holders = Holders::default();
    for records in &mut graph {
        checks.add(mem::take(&mut records.checks));
        holders.add(mem::take(&mut records.holders));
    }
    checks.hold(&holders);
    checks.name(named);
    let mut packages_loaded = true;
    let patterns = patterns_of(scopes);
    let mut reached = reach_owners(&graph, &checks);
    let unseen = reached
        .leads
        .iter()
        .map(|(_, owner)| owner)
        .chain(&reached.ownerless)
        .filter(|label| !covered(&patterns, label))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !unseen.is_empty() {
        let (complete, records) = query(packages_expression(&unseen))?;
        checks.add(records.checks);
        packages_loaded = complete;
        reached = reach_owners(&graph, &checks);
    }
    for (name, owner) in &reached.leads {
        checks.reach(name, owner);
    }
    if !(loaded && packages_loaded) {
        checks.find_unsure(workspace, runner, startup_options)?;
    }
    let sources: BTreeSet<String> = graph
        .iter()
        .flat_map(|records| records.sources.iter().cloned())
        .collect();
    let known: Vec<&Records> = graph.iter().collect();
    let files = graph
        .first()
        .into_iter()
        .flat_map(|direct| {
            direct
                .names
                .iter()
                .filter(|name| !direct.classes.contains_key(*name))
        })
        .cloned()
        .collect();
    let targets = graph
        .first()
        .into_iter()
        .flat_map(|direct| &direct.names)
        .map(|name| {
            let owned = resolved
                .then(|| owned_of(name, &known, &sources, &mut BTreeSet::new()))
                .flatten();
            (name.clone(), owned)
        })
        .collect();
    Ok(Found {
        checks,
        files,
        inert,
        loaded,
        placed: holders.placed(loaded && resolved),
        resolved,
        targets,
    })
}

#[derive(Default)]
struct Lookahead(BTreeMap<String, String>);

impl Lookahead {
    fn ask(
        labels: &[String],
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Self {
        let expression = format!(
            "let p = set({}) in $p + deps($p, 1) + deps(kind(\"^({}) rule$\", $p), {LOOKAHEAD_DEPTH})",
            quote_set(labels),
            PASSING_CLASSES.join("|"),
        );
        query_without_fetching(
            &expression,
            &INPUT_FLAGS,
            SOURCES_LABEL,
            workspace,
            runner,
            startup_options,
        )
        .map_or_else(|_| Self::default(), |result| Self::of(&result.stdout))
    }

    fn of(stdout: &[u8]) -> Self {
        Self(
            String::from_utf8_lossy(stdout)
                .lines()
                .filter_map(|line| {
                    let target: Target = serde_json::from_str(line).ok()?;
                    Some((target.name()?.to_owned(), line.to_owned()))
                })
                .collect(),
        )
    }

    fn answer(&self, labels: &[String]) -> Option<Vec<u8>> {
        let lines = labels
            .iter()
            .map(|label| self.0.get(label).map(String::as_str))
            .collect::<Option<Vec<_>>>()?;
        Some(lines.join("\n").into_bytes())
    }
}

fn patterns_of(scopes: &[String]) -> Vec<String> {
    scopes
        .iter()
        .filter(|scope| !names_one_target(scope))
        .cloned()
        .collect()
}

#[derive(Default)]
struct Reached {
    leads: BTreeSet<(String, String)>,
    ownerless: BTreeSet<String>,
}

fn reach_owners(graph: &[Records], checks: &Checks) -> Reached {
    let mut reached = Reached::default();
    for name in graph.first().into_iter().flat_map(|direct| &direct.names) {
        let mut seen = BTreeSet::new();
        let mut pending = vec![name];
        while let Some(at) = pending.pop() {
            if !seen.insert(at) {
                continue;
            }
            let owners = checks.owners_at(at);
            if owners.is_empty() {
                if checks.is_unchecked(at) {
                    let _lead = reached.leads.insert((name.clone(), at.clone()));
                }
                if graph.iter().any(|records| records.may_be_public(at)) {
                    let _ownerless = reached.ownerless.insert(at.clone());
                }
                pending.extend(graph.iter().flat_map(|records| records.followed(at)));
            }
            for owner in owners {
                let _lead = reached.leads.insert((name.clone(), owner));
            }
        }
    }
    reached
}

fn is_known(graph: &[Records], label: &str) -> bool {
    graph.iter().any(|records| records.contains(label))
}

fn expand(graph: &[Records], members: &mut BTreeSet<String>) -> BTreeSet<String> {
    loop {
        let (known, unknown): (BTreeSet<String>, BTreeSet<String>) = members
            .iter()
            .flat_map(|member| graph.iter().flat_map(|records| records.followed(member)))
            .filter(|label| !members.contains(*label))
            .cloned()
            .partition(|label| is_known(graph, label));
        if known.is_empty() {
            return unknown;
        }
        members.extend(known);
    }
}

fn followed_inputs(graph: &[Records], members: &BTreeSet<String>) -> BTreeSet<String> {
    graph
        .iter()
        .flat_map(|records| {
            records
                .rules
                .iter()
                .filter(|(name, _)| members.contains(*name) || records.forwarding.contains(*name))
                .flat_map(|(_, inputs)| inputs)
        })
        .filter(|label| !is_known(graph, label))
        .cloned()
        .collect()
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
    if FORWARDING_CLASSES.contains(&class.as_str()) || records.inert.contains(name) {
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

fn is_local(label: &str) -> bool {
    label.starts_with("//")
}

#[derive(Debug, Default)]
struct Records {
    checks: Checks,
    classes: BTreeMap<String, String>,
    data_only: BTreeMap<String, BTreeSet<String>>,
    edges: BTreeMap<String, BTreeSet<String>>,
    forwarding: BTreeSet<String>,
    holders: Holders,
    inert: Inert,
    names: BTreeSet<String>,
    opaque: BTreeSet<String>,
    rules: BTreeMap<String, Vec<String>>,
    sources: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    environment_group: Option<Named>,
    generated_file: Option<Named>,
    package_group: Option<Named>,
    rule: Option<RuleRecord>,
    source_file: Option<Named>,
}

impl Target {
    fn name(&self) -> Option<&str> {
        let named = self
            .source_file
            .as_ref()
            .or(self.generated_file.as_ref())
            .or(self.package_group.as_ref())
            .or(self.environment_group.as_ref());
        self.rule
            .as_ref()
            .map(|rule| rule.name.as_str())
            .or_else(|| named.map(|target| target.name.as_str()))
    }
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
    rule_class_key: String,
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

fn noted(rule: &RuleRecord) -> Noted<'_> {
    let attribute = |wanted: &str| {
        rule.attribute
            .iter()
            .find(|attribute| attribute.name == wanted)
    };
    let text = |wanted: &str| attribute(wanted)?.value.get("stringValue")?.as_str();
    Noted {
        name: &rule.name,
        owner: text("owner"),
        tags: attribute("tags")
            .map(Attribute::strings)
            .unwrap_or_default(),
        target: text("target"),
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

fn suite_tests(attributes: &[Attribute]) -> Vec<String> {
    attributes
        .iter()
        .filter(|attribute| attribute.name == "tests")
        .filter_map(|attribute| attribute.value.get("stringListValue"))
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect()
}

impl Records {
    fn parse(stdout: &[u8], rules_dx_root: bool) -> Result<Self, ResolveError> {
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
                let noted = noted(&rule);
                if records.checks.note(&noted).map_err(malformed)? {
                    continue;
                }
                if FORWARDING_CLASSES.contains(&rule.rule_class.as_str()) {
                    let _forwarding = records.forwarding.insert(rule.name.clone());
                }
                if EXPANDING_CLASSES.contains(&rule.rule_class.as_str())
                    && rule.rule_input.is_empty()
                {
                    let _opaque = records.opaque.insert(rule.name.clone());
                }
                let data = data_only(&rule.attribute);
                let edges = followed(&rule.attribute);
                if !edges.is_empty() {
                    drop(records.edges.insert(rule.name.clone(), edges));
                }
                records.inert.note(
                    &rule.name,
                    (&rule.rule_class, &rule.rule_class_key),
                    suite_tests(&rule.attribute),
                    rules_dx_root,
                );
                let holder = Holder {
                    class: &rule.rule_class,
                    inert: records.inert.contains(&rule.name),
                    name: &rule.name,
                    tags: &noted.tags,
                };
                records.holders.note(
                    &holder,
                    rule.attribute
                        .iter()
                        .filter(|attribute| holder.holds(&attribute.name))
                        .flat_map(Attribute::strings),
                    rule.rule_input
                        .iter()
                        .filter(|input| !data.contains(*input))
                        .map(String::as_str),
                );
                if !data.is_empty() {
                    drop(records.data_only.insert(rule.name.clone(), data));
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

    fn followed<'records>(&'records self, name: &str) -> impl Iterator<Item = &'records String> {
        let expanding = self
            .classes
            .get(name)
            .is_some_and(|class| EXPANDING_CLASSES.contains(&class.as_str()));
        self.rules
            .get(name)
            .filter(|_| expanding)
            .into_iter()
            .flatten()
            .chain(self.edges.get(name).into_iter().flatten())
    }

    fn may_be_public(&self, label: &str) -> bool {
        is_local(label)
            && self
                .classes
                .get(label)
                .is_some_and(|class| !EXPANDING_CLASSES.contains(&class.as_str()))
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
    use crate::resolve::{FakeQuery, QueryResult};
    use dx_test_scratch::write;
    use dx_testing::cli::strings;

    fn workspace(scratch: &Path) {
        write(scratch, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
        write(
            scratch,
            ".bazelrc",
            "build --@rules_rust//rust/settings:clippy.toml=//tools/workspace:clippy.toml\n",
        )
        .unwrap();
        write(scratch, "BUILD.bazel", "").unwrap();
        write(scratch, "ruff.toml", "").unwrap();
        write(scratch, "tools/workspace/BUILD.bazel", "").unwrap();
        write(scratch, "tools/workspace/clippy.toml", "").unwrap();
        write(scratch, "pkg/BUILD.bazel", "").unwrap();
        write(scratch, "pkg/a.py", "").unwrap();
    }

    #[test]
    fn flagged_file_is_bound_and_scope_is_kept() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-direct-");
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(&strings(&["pkg", "tools/workspace/clippy.toml"]), root),
            strings(&["tools/workspace/clippy.toml"])
        );
    }

    #[test]
    fn a_root_tool_config_and_a_nested_one_that_a_tool_reads_are_bound() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-root-");
        let root = scratch.path();
        workspace(root);
        write(root, "pkg/ruff.toml", "").unwrap();
        write(root, "pkg/clippy.toml", "").unwrap();
        write(root, "pkg/.swiftlint.yml", "").unwrap();
        assert_eq!(
            bound_config_files(
                &strings(&[
                    "pkg/.swiftlint.yml",
                    "pkg/clippy.toml",
                    "pkg/ruff.toml",
                    "ruff.toml"
                ]),
                root
            ),
            strings(&["pkg/clippy.toml", "pkg/ruff.toml", "ruff.toml"])
        );
    }

    #[test]
    fn a_file_scope_that_no_target_owns_is_unchecked() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-unchecked-");
        let root = scratch.path();
        workspace(root);
        let scopes = strings(&[
            "pkg",
            "//pkg:a.py",
            "./pkg/a.py",
            "tools/workspace/clippy.toml",
        ]);
        let owned = strings(&["tools/workspace/clippy.toml"]);
        assert_eq!(
            unchecked_files(&scopes, root, &owned),
            strings(&["./pkg/a.py"])
        );
        let everything = strings(&["pkg/a.py", "//..."]);
        assert_eq!(
            unchecked_files(&everything, root, &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn ordinary_file_is_not_bound() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-plain-");
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(&strings(&["pkg/a.py"]), root),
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
            bound_config_files(&strings(&["pkg/a.py"]), root),
            Vec::<String>::new()
        );
    }

    #[test]
    fn mixed_scopes_report_only_the_bound_files_in_order() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-mixed-");
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(
                &strings(&["pkg/a.py", "tools/workspace/clippy.toml", "pkg"]),
                root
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
            FakeQuery::ok(
                &[
                    source("//app:gen.in"),
                    source("//app:lib.rs"),
                    rule("//app:linux_arm64", "native_binary", &[]),
                    forwarding,
                ]
                .join("\n"),
            ),
            FakeQuery::ok(&source("//shared:a.json")),
        ]);
        let owned = ScopedSources::default()
            .widen(&strings(&["//app/..."]), root, &query, &[])
            .expect("sources")
            .owned_files;
        assert_eq!(owned, Some(strings(&["app/lib.rs", "shared/a.json"])));
        let expressions = query.expressions();
        assert_eq!(
            expressions,
            strings(&[
                "set(\"//app/...\")",
                "let p = set(\"//app:gen.in\" \"//app:lib.rs\" \"//app:linux_arm64\" \"//shared:files\") \
                 in $p + deps($p, 1) + deps(kind(\"^(alias|filegroup) rule$\", $p), 8)",
                "set(\"//shared:a.json\")",
            ])
        );
        for (argv, _) in &query.calls() {
            assert!(
                argv.contains(&"--output=streamed_jsonproto".to_owned()),
                "{argv:?}"
            );
            assert!(argv.contains(&"--aspect_deps=off".to_owned()), "{argv:?}");
        }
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
                .owned_files,
            Some(strings(&["pkg/a.py"]))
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
            stdout: serde_json::json!({
                "type": "RULE",
                "rule": {
                    "name": "//pkg:lib",
                    "ruleClass": "py_library",
                    "ruleInput": ["//pkg:a.py"],
                    "attribute": [{
                        "name": "srcs",
                        "type": "LABEL_LIST",
                        "stringListValue": ["//pkg:a.py"],
                    }],
                },
            })
            .to_string()
            .into_bytes(),
            stderr: b"ERROR: no such package 'broken'\n".to_vec(),
        };
        let query = FakeQuery::new(vec![partial, FakeQuery::ok(&source("//pkg:a.py"))]);
        let widened = ScopedSources::default()
            .widen(&strings(&["//pkg/..."]), root, &query, &[])
            .expect("sources");
        assert_eq!(widened.owned_files, None);
        assert_eq!(
            widened.placed,
            Some(Placed {
                complete: false,
                files: BTreeSet::from(["pkg/a.py".to_owned()]),
                ..Placed::default()
            })
        );
        let rerun = FakeQuery::new(vec![
            FakeQuery::ok(&rule("//pkg:lib", "py_library", &["//pkg:a.py"])),
            FakeQuery::ok(&source("//pkg:a.py")),
        ]);
        assert_eq!(
            ScopedSources::default()
                .widen(&strings(&["//pkg/..."]), root, &rerun, &[])
                .expect("rerun")
                .owned_files,
            Some(strings(&["pkg/a.py"]))
        );
        assert_eq!(rerun.calls().len(), 2);
    }

    #[test]
    fn everything_scope_binds_nothing() {
        let scratch = dx_test_scratch::tempdir("dx-config-scope-all-");
        let root = scratch.path();
        workspace(root);
        assert_eq!(
            bound_config_files(&strings(&["//...", "tools/workspace/clippy.toml"]), root),
            Vec::<String>::new()
        );
    }
}
