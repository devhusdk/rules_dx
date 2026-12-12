use alloc::collections::{BTreeMap, BTreeSet};
use dx_process::SettinglessVerb;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use dx_path::label::{Label, Repo};
use serde_json::Value;

use super::graph_cache::par_map;
use super::{QueryRunner, ResolveError};
use crate::args::{TagFilter, takes_coverage};

const OPT_IN_TAG: &str = "dx-clippy-all-hosts";

const EXPRESSION: &str = "kind('rule', //...)";

const ROOT_EXPRESSION: &str = "kind('rule', //... + @dx_prebuilt//...)";

const SOURCE_EDGES: [&str; 6] = [
    "aspect_hints",
    "beam",
    "beam_files_dir",
    "crate",
    "dx_tfm_variants",
    "upstream",
];

const FORWARDING_KINDS: [&str; 2] = ["filegroup", "genrule"];

const UNCHECKED_KINDS: [&str; 5] = [
    "filegroup",
    "genquery",
    "genrule",
    "starlark_doc_extract",
    "test_suite",
];

pub const QUERY_FLAGS: [&str; 7] = [
    "--keep_going",
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=aspect_hints,beam,beam_files_dir,crate,dx_tfm_variants,generator_name,size,tags,upstream",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--",
];

#[derive(Debug)]
pub struct RuleGraph {
    filter_tags: HashMap<String, Vec<String>>,
    generators: HashMap<String, String>,
    inputs: BTreeMap<String, Vec<String>>,
    kinds: HashMap<String, String>,
    manual: HashSet<String>,
    opt_in: HashSet<String>,
    release: HashSet<String>,
    source_readers: HashMap<String, Vec<String>>,
    test_tags: HashMap<String, Vec<String>>,
    unloaded: Option<Unloaded>,
    users: HashMap<String, Vec<String>>,
}

#[derive(Debug)]
struct Unloaded {
    expression: &'static str,
    failure: super::QueryFailure,
    packages: BTreeSet<String>,
}

struct Reached<'a> {
    reached: HashSet<&'a str>,
    seeds: &'a [String],
}

struct Kind {
    class: String,
    size: Option<String>,
    suite: bool,
    tags: Vec<String>,
}

struct Record {
    generator: Option<String>,
    inputs: Vec<String>,
    kind: Option<Kind>,
    manual: bool,
    name: String,
    opt_in: bool,
    produced: Vec<String>,
    reads: Vec<String>,
    release: bool,
}

impl RuleGraph {
    #[must_use]
    #[inline]
    pub fn admits_any(&self, tests: &[String], filter: &TagFilter) -> bool {
        tests.iter().any(|test| {
            self.test_tags
                .get(test)
                .is_none_or(|tags| filter.admits(tags))
        })
    }

    #[must_use]
    #[inline]
    pub fn affected(&self, scopes: &[String]) -> Vec<String> {
        self.keep(self.reach(scopes), |_| true)
    }

    #[must_use]
    #[inline]
    pub fn affected_tests(&self, seeds: &[String], rules: &[String]) -> Vec<String> {
        let reached = self.reach(seeds);
        self.collect_tests(rules, Some(&Reached { reached, seeds }))
    }

    #[must_use]
    #[inline]
    pub fn buildable(&self, mut rules: Vec<String>, requested: &[String]) -> Vec<String> {
        rules.retain(|rule| {
            !self.manual.contains(rule)
                || self.opt_in.contains(rule)
                || requested.iter().any(|label| label == rule)
        });
        rules
    }

    #[must_use]
    #[inline]
    pub fn checked(&self, mut rules: Vec<String>) -> Vec<String> {
        rules.retain(|rule| !UNCHECKED_KINDS.iter().any(|kind| self.is_kind(rule, kind)));
        rules
    }

    fn collect_tests(&self, rules: &[String], reached: Option<&Reached<'_>>) -> Vec<String> {
        let mut tests: Vec<String> = rules
            .iter()
            .flat_map(|rule| self.expand_tests(rule, reached, &mut Vec::new()))
            .map(str::to_owned)
            .collect();
        tests.sort();
        tests.dedup();
        tests
    }

    #[must_use]
    #[inline]
    pub fn coverage_split(&self, tests: &[String]) -> (Vec<String>, Vec<String>) {
        tests.iter().cloned().partition(|test| {
            self.test_tags
                .get(test)
                .is_none_or(|tags| takes_coverage(tags))
        })
    }

    #[must_use]
    #[inline]
    pub fn declared_by(&self, package: &str, names: &BTreeSet<String>) -> Vec<String> {
        let target = |label: &str| {
            Label::parse(label)
                .filter(|label| {
                    label.repo == Repo::Local && !label.relative && label.package == package
                })
                .map(|label| label.name.to_owned())
        };
        let rules = self.inputs.keys().filter(|rule| {
            target(rule).is_some_and(|name| {
                names.contains(&name)
                    || self
                        .generators
                        .get(*rule)
                        .is_some_and(|call| names.contains(call))
            })
        });
        let labels: BTreeSet<&String> = rules.collect();
        labels.into_iter().cloned().collect()
    }

    pub(crate) fn dependents_of_kind(
        &self,
        label: &str,
        kind: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        self.keep(self.reach(&self.seeds_for(label)), |rule| {
            self.kinds.get(rule).is_some_and(|class| kind(class))
        })
    }

    #[must_use]
    #[inline]
    pub fn deployments(&self, scopes: &[String]) -> Vec<String> {
        let mut rules = self.reached_of_kind(scopes, |kind| kind == "deployment");
        rules.retain(|rule| self.release.contains(rule));
        rules
    }

    fn expand_tests<'a>(
        &'a self,
        rule: &'a str,
        reached: Option<&Reached<'_>>,
        stack: &mut Vec<&'a str>,
    ) -> Vec<&'a str> {
        let Some(kind) = self.kinds.get(rule) else {
            return Vec::new();
        };
        if is_test_kind(kind) {
            return vec![rule];
        }
        if kind != "test_suite" || stack.contains(&rule) {
            return Vec::new();
        }
        stack.push(rule);
        let reached = reached.filter(|reached| !in_scopes(reached.seeds, rule));
        let suite_tags = self.filter_tags.get(rule).map_or(&[][..], Vec::as_slice);
        let mut tests = Vec::new();
        let members = self.inputs.get(rule).into_iter().flatten();
        for member in members.filter(|member| {
            reached.is_none_or(|reached| reached.reached.contains(member.as_str()))
        }) {
            for test in self.expand_tests(member, reached, stack) {
                let tags = self.filter_tags.get(test).map_or(&[][..], Vec::as_slice);
                if suite_admits(suite_tags, tags) {
                    tests.push(test);
                }
            }
        }
        let _unused = stack.pop();
        tests
    }

    pub(crate) fn external_inputs(&self) -> impl Iterator<Item = &str> {
        self.users
            .keys()
            .map(String::as_str)
            .filter(|label| label.starts_with("@@"))
    }

    pub(crate) fn external_labels(&self) -> impl Iterator<Item = &str> {
        self.users
            .keys()
            .map(String::as_str)
            .filter(|label| label.starts_with('@'))
    }

    pub(crate) fn inputs_of(&self, rules: &[String]) -> HashSet<&str> {
        rules
            .iter()
            .filter_map(|rule| self.inputs.get(rule))
            .flatten()
            .map(String::as_str)
            .collect()
    }

    fn is_kind(&self, rule: &str, kind: &str) -> bool {
        self.kinds.get(rule).is_some_and(|class| class == kind)
    }

    fn keep(&self, reached: HashSet<&str>, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let mut rules: Vec<String> = reached
            .into_iter()
            .filter(|label| self.inputs.contains_key(*label) && wanted(label))
            .map(str::to_owned)
            .collect();
        rules.sort();
        rules
    }

    #[must_use]
    #[inline]
    pub fn kinds_reading(&self, reads: impl Fn(&str) -> bool) -> BTreeSet<String> {
        self.inputs
            .iter()
            .filter(|entry| {
                let (rule, inputs) = (&entry.0, &entry.1);
                local_label(rule).is_some()
                    && inputs
                        .iter()
                        .filter_map(|input| local_label(input))
                        .any(|input| reads(input.name.rsplit('/').next().unwrap_or(input.name)))
            })
            .filter_map(|(rule, _)| self.kinds.get(rule).cloned())
            .collect()
    }

    fn link_back_into_main_repo(&mut self, name: &str, inputs: &[String]) {
        for input in inputs.iter().filter(|input| input.starts_with("//")) {
            self.users
                .entry(input.clone())
                .or_default()
                .push(name.to_owned());
        }
    }

    #[inline]
    pub fn load(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let expression = expression(workspace);
        let argv = query_argv(workspace, startup_options);
        let result = ResolveError::run_partial(runner, &argv, workspace, expression)?;
        let unloaded = if result.code == Some(0i32) {
            None
        } else {
            let failure = super::QueryFailure::exited(&result);
            let packages = broken_packages(workspace, &result.stderr)
                .ok_or_else(|| ResolveError::query(expression, failure.clone()))?;
            Some(Unloaded {
                expression,
                failure,
                packages,
            })
        };
        let text = String::from_utf8(result.stdout).ok().ok_or_else(|| {
            ResolveError::query(
                expression,
                super::QueryFailure::Output {
                    detail: "query output is not UTF-8".to_owned(),
                },
            )
        })?;
        let mut outputs: Vec<(String, Vec<String>)> = Vec::new();
        let mut graph = Self {
            inputs: BTreeMap::new(),
            users: HashMap::new(),
            manual: HashSet::new(),
            opt_in: HashSet::new(),
            release: HashSet::new(),
            kinds: HashMap::new(),
            filter_tags: HashMap::new(),
            test_tags: HashMap::new(),
            source_readers: HashMap::new(),
            generators: HashMap::new(),
            unloaded,
        };
        for record in parse_records(&text, expression)?.into_iter().flatten() {
            let Record {
                name,
                inputs,
                produced,
                reads,
                generator,
                manual,
                opt_in,
                release,
                kind,
            } = record;
            if name.starts_with('@') {
                graph.link_back_into_main_repo(&name, &inputs);
                continue;
            }
            if !produced.is_empty() {
                outputs.push((name.clone(), produced));
            }
            for input in &inputs {
                graph
                    .users
                    .entry(input.clone())
                    .or_default()
                    .push(name.clone());
            }
            for read in reads {
                graph
                    .source_readers
                    .entry(read)
                    .or_default()
                    .push(name.clone());
            }
            if let Some(parent) = generator {
                let _unused = graph.generators.insert(name.clone(), parent);
            }
            if manual {
                let _unused = graph.manual.insert(name.clone());
            }
            if opt_in {
                let _unused = graph.opt_in.insert(name.clone());
            }
            if release {
                let _unused = graph.release.insert(name.clone());
            }
            if let Some(Kind {
                class,
                tags,
                size,
                suite,
            }) = kind
            {
                if let Some(weight) = size {
                    let _unused = graph.test_tags.insert(name.clone(), tags.clone());
                    let mut with_size = tags;
                    with_size.push(weight);
                    drop(graph.filter_tags.insert(name.clone(), with_size));
                } else if suite {
                    let _unused = graph.filter_tags.insert(name.clone(), tags);
                }
                let _unused = graph.kinds.insert(name.clone(), class);
            }
            let _unused = graph.inputs.insert(name, inputs);
        }
        for (name, produced) in outputs {
            let consumers: Vec<String> = produced
                .iter()
                .filter_map(|output| graph.users.get(output))
                .flatten()
                .cloned()
                .collect();
            if !consumers.is_empty() {
                graph
                    .source_readers
                    .entry(name.clone())
                    .or_default()
                    .extend(consumers.iter().cloned());
                graph.users.entry(name).or_default().extend(consumers);
            }
        }
        Ok(graph)
    }

    #[must_use]
    #[inline]
    pub fn main_repo_input_paths(&self) -> HashSet<String> {
        self.users
            .keys()
            .filter_map(|label| Label::parse(label))
            .filter(|label| label.repo == Repo::Local && !label.relative)
            .map(|label| label.file_path())
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn own_sources(&self, scopes: &[String]) -> Vec<String> {
        self.keep(self.owned(scopes), |rule| !self.manual.contains(rule))
    }

    #[must_use]
    #[inline]
    pub fn own_sources_and_direct_users(&self, scopes: &[String]) -> Vec<String> {
        let mut reached = self.owned(scopes);
        reached.extend(self.direct_users(&reached));
        self.keep(reached, |rule| !self.manual.contains(rule))
    }

    fn direct_users<'a>(&'a self, rules: &HashSet<&str>) -> HashSet<&'a str> {
        let mut pending: Vec<&str> = rules
            .iter()
            .filter_map(|rule| self.users.get(*rule))
            .flatten()
            .map(String::as_str)
            .collect();
        let mut users: HashSet<&str> = HashSet::new();
        while let Some(user) = pending.pop() {
            if users.insert(user) && self.is_kind(user, "alias") {
                pending.extend(
                    self.users
                        .get(user)
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                );
            }
        }
        users
    }

    pub(crate) fn near_test_candidates(&self, owners: &[String]) -> Vec<String> {
        let owner_set: HashSet<&str> = owners.iter().map(String::as_str).collect();
        let packages: HashSet<&str> = owners
            .iter()
            .filter_map(|owner| owner.rsplit_once(':').map(|(package, _)| package))
            .collect();
        let mut near = self.direct_users(&owner_set);
        near.extend(owner_set.iter().copied());
        near.extend(self.inputs.keys().map(String::as_str).filter(|rule| {
            rule.rsplit_once(':')
                .is_some_and(|(package, _)| packages.contains(package))
        }));
        self.keep(near, |label| {
            !self.manual.contains(label) || owners.iter().any(|owner| owner == label)
        })
    }

    fn owned<'a>(&'a self, scopes: &[String]) -> HashSet<&'a str> {
        let mut pending: Vec<&str> = self
            .inputs
            .keys()
            .map(String::as_str)
            .filter(|rule| in_scopes(scopes, rule))
            .collect();
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(rule) = pending.pop() {
            if !seen.insert(rule) {
                continue;
            }
            if let Some(readers) = self.source_readers.get(rule) {
                pending.extend(readers.iter().map(String::as_str));
            }
            let forwards = FORWARDING_KINDS.iter().any(|kind| self.is_kind(rule, kind));
            pending.extend(
                self.users
                    .get(rule)
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .filter(|user| forwards || self.is_kind(user, "alias")),
            );
        }
        seen
    }

    pub(crate) fn owners_of(&self, labels: &[String]) -> Vec<String> {
        let mut owners: Vec<String> = labels
            .iter()
            .filter_map(|label| self.users.get(label))
            .flatten()
            .cloned()
            .collect();
        owners.sort();
        owners.dedup();
        owners
    }

    fn reach<'a>(&'a self, scopes: &'a [String]) -> HashSet<&'a str> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending: Vec<&str> = Vec::new();
        let patterns: Vec<&str> = scopes
            .iter()
            .map(String::as_str)
            .filter(|scope| is_pattern(scope))
            .collect();
        for scope in scopes {
            if self.users.contains_key(scope.as_str()) {
                pending.push(scope);
            }
            if let Some((rule, _)) = self.inputs.get_key_value(scope.as_str()) {
                pending.push(rule);
            }
        }
        if !patterns.is_empty() {
            for rule in self.inputs.keys() {
                if patterns.iter().any(|scope| matches_scope(scope, rule)) {
                    pending.push(rule);
                }
            }
        }
        while let Some(label) = pending.pop() {
            if !seen.insert(label) {
                continue;
            }
            if let Some(users) = self.users.get(label) {
                pending.extend(users.iter().map(String::as_str));
            }
        }
        seen
    }

    pub(crate) fn reached_of_kind(
        &self,
        seeds: &[String],
        kind: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        self.keep(self.reach(seeds), |rule| {
            self.kinds.get(rule).is_some_and(|class| kind(class))
        })
    }

    pub(crate) fn reached_rules(&self, seeds: &[String]) -> Vec<String> {
        self.keep(self.reach(seeds), |_| true)
    }

    pub(crate) fn readers_of(&self, settings: &[String]) -> Vec<String> {
        let seeds: Vec<String> = settings
            .iter()
            .flat_map(|setting| self.seeds_for(setting))
            .collect();
        self.keep(self.reach(&seeds), |rule| !is_pattern(rule))
    }

    pub(crate) fn require_loaded<'a>(
        &self,
        labels: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), ResolveError> {
        let Some(unloaded) = self.unloaded.as_ref() else {
            return Ok(());
        };
        let broken = labels
            .into_iter()
            .filter_map(Label::parse)
            .any(|label| label.repo == Repo::Local && unloaded.packages.contains(label.package));
        if broken {
            return Err(ResolveError::query(
                unloaded.expression,
                unloaded.failure.clone(),
            ));
        }
        Ok(())
    }

    #[must_use]
    #[inline]
    pub fn rules_of_kinds(&self, kinds: &BTreeSet<String>) -> Vec<String> {
        let rules = self
            .inputs
            .keys()
            .map(String::as_str)
            .filter(|rule| local_label(rule).is_some())
            .filter(|rule| {
                self.kinds
                    .get(*rule)
                    .is_some_and(|kind| kinds.contains(kind))
            })
            .collect();
        self.keep(rules, |rule| !self.manual.contains(rule))
    }

    fn seeds_for(&self, label: &str) -> Vec<String> {
        if let Some(rest) = label
            .strip_prefix("@@//")
            .or_else(|| label.strip_prefix("@//"))
        {
            return vec![format!("//{rest}")];
        }
        if label.starts_with("//") || label.starts_with("@@") {
            return vec![label.to_owned()];
        }
        let Some((name, rest)) = label
            .strip_prefix('@')
            .and_then(|apparent| apparent.split_once("//"))
        else {
            return vec![label.to_owned()];
        };
        let mut seeds: Vec<String> = self
            .external_inputs()
            .filter(|input| {
                input
                    .strip_prefix("@@")
                    .and_then(|canonical| canonical.split_once("//"))
                    .is_some_and(|(repo, path)| path == rest && apparent_repo_matches(repo, name))
            })
            .map(str::to_owned)
            .collect();
        if seeds.is_empty() {
            seeds.push(label.to_owned());
        }
        seeds.sort();
        seeds
    }

    pub(crate) fn selects_any_rule(&self, scope: &str) -> bool {
        self.inputs.keys().any(|rule| matches_scope(scope, rule))
    }

    #[must_use]
    #[inline]
    pub fn tests_of(&self, rules: &[String]) -> Vec<String> {
        self.collect_tests(rules, None)
    }

    #[inline]
    pub fn top_level(&self, scopes: &[String]) -> Vec<String> {
        let selected: HashSet<&str> = self
            .inputs
            .keys()
            .map(String::as_str)
            .filter(|rule| {
                let exact = scopes.iter().any(|scope| scope == rule);
                let matched = scopes.iter().any(|scope| matches_scope(scope, rule));
                matched && (exact || !self.manual.contains(*rule))
            })
            .collect();
        let mut covered: HashSet<&str> = HashSet::new();
        let mut pending: Vec<&str> = selected.iter().copied().collect();
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(label) = pending.pop() {
            if !seen.insert(label) {
                continue;
            }
            for input in self.inputs.get(label).into_iter().flatten() {
                if input != label && selected.contains(input.as_str()) {
                    let _unused = covered.insert(input);
                }
                pending.push(input);
            }
        }
        let mut top: Vec<String> = selected
            .into_iter()
            .filter(|rule| !covered.contains(rule))
            .map(str::to_owned)
            .collect();
        top.sort();
        top
    }

    #[must_use]
    #[inline]
    pub fn unloaded_packages(&self) -> Vec<String> {
        self.unloaded.as_ref().map_or_else(Vec::new, |unloaded| {
            unloaded
                .packages
                .iter()
                .map(|package| format!("//{package}"))
                .collect()
        })
    }

    pub(crate) fn users_of<'a>(&'a self, owners: &'a [String]) -> HashSet<&'a str> {
        self.reach(owners)
    }
}

fn expression(workspace: &Path) -> &'static str {
    if dx_adopt::is_rules_dx_root(workspace) {
        ROOT_EXPRESSION
    } else {
        EXPRESSION
    }
}

pub(crate) fn query_argv(workspace: &Path, startup_options: &[String]) -> Vec<String> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(QUERY_FLAGS.iter().map(|flag| (*flag).to_owned()));
    argv.push(expression(workspace).to_owned());
    argv
}

pub(crate) fn is_graph_query(argv: &[String]) -> bool {
    let Some((last, flags)) = argv.split_last() else {
        return false;
    };
    let Some(head_len) = flags.len().checked_sub(QUERY_FLAGS.len()) else {
        return false;
    };
    let (head, have) = flags.split_at(head_len);
    [EXPRESSION, ROOT_EXPRESSION].contains(&last.as_str())
        && have
            .iter()
            .zip(QUERY_FLAGS)
            .all(|(have, want)| have == want)
        && head
            .iter()
            .skip(1)
            .find(|arg| !arg.starts_with('-'))
            .is_some_and(|verb| verb == SettinglessVerb::Query.name())
}

fn broken_packages(workspace: &Path, stderr: &[u8]) -> Option<BTreeSet<String>> {
    let roots: Vec<String> = [Some(workspace.to_path_buf()), workspace.canonicalize().ok()]
        .into_iter()
        .flatten()
        .map(|root| root.to_string_lossy().replace('\\', "/"))
        .collect();
    let text = String::from_utf8_lossy(stderr);
    let mut found = false;
    let mut packages = BTreeSet::new();
    for line in text.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
        let Some(package) = error_package(line, &roots) else {
            continue;
        };
        found = true;
        if let ErrorPackage::Main(package) = package {
            let _unused = packages.insert(package);
        }
    }
    found.then_some(packages)
}

enum ErrorPackage {
    Main(String),
    External,
}

fn error_package(line: &str, roots: &[String]) -> Option<ErrorPackage> {
    build_file_package(line, roots).or_else(|| named_package(line))
}

fn build_file_package(line: &str, roots: &[String]) -> Option<ErrorPackage> {
    let line = line.replace('\\', "/");
    let path = line.split(": ").next()?;
    let dir = ["/BUILD.bazel:", "/BUILD:"]
        .into_iter()
        .find_map(|marker| path.find(marker))
        .and_then(|end| path.get(..end))?;
    let package = roots.iter().find_map(|root| {
        if dir == root {
            return Some(String::new());
        }
        dir.strip_prefix(root.as_str())?
            .strip_prefix('/')
            .map(str::to_owned)
    });
    Some(package.map_or(ErrorPackage::External, ErrorPackage::Main))
}

fn named_package(line: &str) -> Option<ErrorPackage> {
    let quoted = ["error loading package '", "no such package '"]
        .into_iter()
        .find_map(|marker| line.split_once(marker))
        .and_then(|(_, tail)| tail.split('\'').next());
    let package = quoted.or_else(|| {
        line.strip_prefix("package contains errors: ")?
            .split(": ")
            .next()
    })?;
    Some(main_package(package))
}

fn main_package(package: &str) -> ErrorPackage {
    if package.starts_with('@') {
        return ErrorPackage::External;
    }
    ErrorPackage::Main(package.strip_prefix("//").unwrap_or(package).to_owned())
}

fn is_test_kind(kind: &str) -> bool {
    kind.ends_with("_test")
}

fn strings_of(rule: &Value, key: &str) -> Vec<String> {
    rule.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn record_of(value: &Value) -> Option<Record> {
    let rule = value.get("rule")?;
    let name = rule.get("name").and_then(Value::as_str)?.to_owned();
    let inputs = strings_of(rule, "ruleInput");
    if name.starts_with('@') {
        return Some(Record {
            name,
            inputs,
            produced: Vec::new(),
            reads: Vec::new(),
            generator: None,
            manual: false,
            opt_in: false,
            release: false,
            kind: None,
        });
    }
    let tags = tags_of(rule);
    let kind = rule
        .get("ruleClass")
        .and_then(Value::as_str)
        .map(|class| Kind {
            class: class.to_owned(),
            size: is_test_kind(class).then(|| {
                attribute(rule, "size")
                    .and_then(|size| size.get("stringValue"))
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_owned()
            }),
            suite: class == "test_suite",
            tags: tags.clone(),
        });
    Some(Record {
        produced: strings_of(rule, "ruleOutput"),
        reads: source_edge_labels(rule),
        generator: attribute(rule, "generator_name")
            .and_then(|generator| generator.get("stringValue"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        manual: has_manual_tag(rule) || tags.iter().any(|tag| tag == OPT_IN_TAG),
        opt_in: tags.iter().any(|tag| tag == OPT_IN_TAG),
        release: tags.iter().any(|tag| tag == "release"),
        kind,
        name,
        inputs,
    })
}

fn parse_records(
    text: &str,
    expression: &'static str,
) -> Result<Vec<Option<Record>>, ResolveError> {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let parsed = par_map(&lines, |line| {
        serde_json::from_str::<Value>(line).map(|value| record_of(&value))
    });
    let mut records = Vec::with_capacity(parsed.len());
    for entry in parsed {
        records.push(entry.map_err(|error| {
            ResolveError::query(
                expression,
                super::QueryFailure::Output {
                    detail: format!("query output is not JSON: {error}"),
                },
            )
        })?);
    }
    Ok(records)
}

fn attribute<'a>(rule: &'a Value, wanted: &str) -> Option<&'a Value> {
    rule.get("attribute")
        .and_then(Value::as_array)?
        .iter()
        .find(|attribute| attribute.get("name").and_then(Value::as_str) == Some(wanted))
}

fn source_edge_labels(rule: &Value) -> Vec<String> {
    let attributes = rule.get("attribute").and_then(Value::as_array);
    attributes
        .into_iter()
        .flatten()
        .filter(|attribute| {
            attribute
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| SOURCE_EDGES.contains(&name))
        })
        .flat_map(|attribute| {
            let branches = attribute
                .get("selectorList")
                .and_then(|selects| selects.get("elements"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|select| select.get("entries").and_then(Value::as_array))
                .flatten();
            core::iter::once(attribute).chain(branches)
        })
        .flat_map(|value| {
            let lists = value
                .get("stringListValue")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            value.get("stringValue").into_iter().chain(lists)
        })
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn tags_of(rule: &Value) -> Vec<String> {
    attribute(rule, "tags")
        .and_then(|tags| tags.get("stringListValue"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn suite_admits(suite_tags: &[String], tags: &[String]) -> bool {
    suite_tags
        .iter()
        .filter(|tag| tag.as_str() != "manual")
        .all(|tag| match tag.strip_prefix('-') {
            Some(excluded) => !tags.iter().any(|have| have == excluded),
            None => tags.iter().any(|have| have == tag),
        })
}

fn has_manual_tag(rule: &Value) -> bool {
    has_tag(rule, "manual")
}

fn has_tag(rule: &Value, wanted: &str) -> bool {
    let Some(attributes) = rule.get("attribute").and_then(Value::as_array) else {
        return false;
    };
    attributes
        .iter()
        .filter(|attribute| attribute.get("name").and_then(Value::as_str) == Some("tags"))
        .filter_map(|attribute| attribute.get("stringListValue").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .any(|tag| {
            tag.split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .any(|word| word == wanted)
        })
}

pub(crate) fn is_pattern(scope: &str) -> bool {
    scope.ends_with("/...") || scope.ends_with(":all") || scope.ends_with(":*")
}

fn in_scopes(scopes: &[String], rule: &str) -> bool {
    scopes
        .iter()
        .any(|scope| scope == rule || (is_pattern(scope) && matches_scope(scope, rule)))
}

fn matches_scope(scope: &str, label: &str) -> bool {
    if scope == label {
        return true;
    }
    let (Some(pattern), Some(rule)) = (Label::parse(scope), Label::parse(label)) else {
        return false;
    };
    if pattern.relative || rule.relative || pattern.repo != rule.repo {
        return false;
    }
    if pattern.package == "..." && pattern.name == "..." {
        return true;
    }
    if let Some(root) = pattern.package.strip_suffix("/...")
        && pattern.name == "..."
    {
        return rule.package == root
            || rule
                .package
                .strip_prefix(root)
                .is_some_and(|tail| tail.starts_with('/'));
    }
    matches!(pattern.name, "all" | "*") && pattern.package == rule.package
}

fn local_label(label: &str) -> Option<Label<'_>> {
    Label::parse(label).filter(|label| label.repo == Repo::Local && !label.relative)
}

pub(crate) fn apparent_repo_matches(repo: &str, name: &str) -> bool {
    repo == name || repo.strip_suffix('+') == Some(name) || repo.ends_with(&format!("+{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::QueryResult;
    use core::cell::RefCell;
    use dx_testing::cli::{graph_rule as rule, graph_rule_of_kind, graph_stdout, strings};

    const HUB_DX: &str = "@@+dx_prebuilt+dx_prebuilt//:dx";

    const HUB_LUA_LOCK: &str = "@@+dx_prebuilt+dx_prebuilt//dx:lua_lock";

    const HUB_PERL_LOCK: &str = "@@+dx_prebuilt+dx_prebuilt//dx:perl_lock";

    pub(crate) struct Answer {
        pub(crate) argv: RefCell<Vec<Vec<String>>>,
        pub(crate) code: Option<i32>,
        pub(crate) stdout: String,
    }

    impl QueryRunner for Answer {
        fn run_query(&self, argv: &[String], _cwd: &Path) -> std::io::Result<QueryResult> {
            self.argv.borrow_mut().push(argv.to_vec());
            Ok(QueryResult {
                code: self.code,
                stdout: self.stdout.clone().into_bytes(),
                stderr: b"ERROR: no such package\n".to_vec(),
            })
        }
    }

    fn graph(lines: &[String]) -> RuleGraph {
        let answer = Answer {
            code: Some(0i32),
            stdout: graph_stdout(lines),
            argv: RefCell::new(Vec::new()),
        };
        RuleGraph::load(Path::new("/w"), &answer, &[]).expect("graph")
    }

    #[test]
    fn scopes_match_by_repo_package_and_name() {
        for (scope, label) in [
            ("//p:n", "//p:n"),
            ("//...", "//p/q:n"),
            ("//...", "//:n"),
            ("//p/...", "//p:n"),
            ("//p/...", "//p/q:n"),
            ("//p:all", "//p:n"),
            ("//p:*", "//p:n"),
            ("@@r+//...", "@@r+//p:n"),
            ("@@r+//p:all", "@@r+//p:n"),
            ("@r//p/...", "@r//p/q:n"),
        ] {
            assert!(matches_scope(scope, label), "{scope} {label}");
        }
        for (scope, label) in [
            ("//p:n", "//p:m"),
            ("//...", "@@r+//p:n"),
            ("@@r+//...", "//p:n"),
            ("@r//...", "@@r+//p:n"),
            ("//p/...", "//pq:n"),
            ("//p:all", "//p/q:n"),
            ("//p:all", "@@r+//p:n"),
            (":all", "//p:n"),
            ("//p/...:x", "//p:x"),
        ] {
            assert!(!matches_scope(scope, label), "{scope} {label}");
        }
    }

    #[test]
    fn declared_by_finds_named_and_generated_labels() {
        let generated = serde_json::json!({"type": "RULE", "rule": {
            "name": "//:node_modules/pkg",
            "attribute": [{"name": "generator_name", "stringValue": "node_modules"}],
        }})
        .to_string();
        let graph = graph(&[
            rule("//:schema", &["//:schema.json"], &[]),
            rule("//:schema_test", &["//:schema"], &[]),
            generated,
            rule("//:user", &["//:node_modules/pkg", "//:gone_bin"], &[]),
            rule("//sub:schema", &[], &[]),
        ]);
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(graph.declared_by("", &names(&["schema"])), ["//:schema"]);
        assert_eq!(
            graph.declared_by("", &names(&["node_modules"])),
            ["//:node_modules/pkg"]
        );
        assert_eq!(
            graph.declared_by("", &names(&["gone"])),
            Vec::<String>::new()
        );
        assert_eq!(
            graph.declared_by("sub", &names(&["absent"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn top_level_drops_rules_another_selected_rule_uses() {
        let graph = graph(&[
            rule("//a:lib", &["//a:a.py"], &[]),
            rule("//a:mid", &["//a:lib"], &[]),
            rule("//a:bin", &["//a:mid"], &[]),
        ]);
        assert_eq!(graph.top_level(&strings(&["//a/..."])), ["//a:bin"]);
        assert_eq!(
            graph.top_level(&strings(&["//a:lib", "//a:mid"])),
            ["//a:mid"]
        );
    }

    #[test]
    fn top_level_keeps_independent_rules() {
        let graph = graph(&[
            rule("//a:one", &["//a:one.py"], &[]),
            rule("//a:two", &["//a:two.py"], &[]),
        ]);
        assert_eq!(
            graph.top_level(&strings(&["//a:all"])),
            ["//a:one", "//a:two"]
        );
    }

    #[test]
    fn buildable_drops_manual_rules_unless_named_but_keeps_opt_in_rules() {
        let graph = graph(&[
            rule("//a:lib", &[], &[]),
            rule("//a:hand", &["//a:lib"], &["manual"]),
            rule("//a:all_hosts", &["//a:lib"], &["dx-clippy-all-hosts"]),
        ]);
        let reached = graph.affected(&strings(&["//a:lib"]));
        assert_eq!(
            graph.buildable(reached.clone(), &strings(&["//a:lib"])),
            ["//a:all_hosts", "//a:lib"]
        );
        assert_eq!(
            graph.buildable(reached, &strings(&["//a:hand"])),
            ["//a:all_hosts", "//a:hand", "//a:lib"]
        );
    }

    #[test]
    fn top_level_drops_manual_rules_unless_named() {
        let graph = graph(&[
            rule("//a:one", &[], &[]),
            rule("//a:hand", &[], &["manual"]),
        ]);
        assert_eq!(graph.top_level(&strings(&["//a/..."])), ["//a:one"]);
        assert_eq!(
            graph.top_level(&strings(&["//a/...", "//a:hand"])),
            ["//a:hand", "//a:one"]
        );
    }

    #[test]
    fn opt_in_all_hosts_lint_rules_are_affected_but_top_level_only_when_named() {
        let graph = graph(&[
            rule("//a:lib", &[], &[]),
            rule("//a:lib_lint_test", &["//a:lib"], &[]),
            rule(
                "//a:lib_linux_arm64_lint_test",
                &["//a:lib"],
                &["dx-clippy-all-hosts"],
            ),
        ]);
        assert_eq!(
            graph.affected(&strings(&["//a:lib"])),
            [
                "//a:lib",
                "//a:lib_lint_test",
                "//a:lib_linux_arm64_lint_test"
            ]
        );
        assert_eq!(
            graph.top_level(&strings(&["//a/...", "//a:lib_linux_arm64_lint_test"])),
            ["//a:lib_lint_test", "//a:lib_linux_arm64_lint_test"]
        );
    }

    fn sample() -> RuleGraph {
        graph(&[
            rule("//a:lib", &["//a:a.txt", "//a:BUILD.bazel"], &[]),
            rule("//a:t", &["//a:lib"], &["premanual", "size"]),
            rule("//b:t", &["//a:lib", "@@ruby+x//:ruby"], &[]),
            rule("//c:m", &["//a:lib"], &["manual"]),
            rule("//c:t", &["//c:m"], &[]),
            rule("//d:lone", &["@@android+sdk//:core"], &[]),
        ])
    }

    #[test]
    fn main_repo_input_paths_map_labels_to_workspace_paths() {
        let graph = graph(&[
            rule("//a:lib", &["//a:a.rs", "//a/sub:b.rs", "//:root.rs"], &[]),
            rule(
                "//c:m",
                &["@@ext+x//:ruby", "@//d:d.rs", "//c:sel_arm.rs"],
                &["manual"],
            ),
        ]);
        let paths = graph.main_repo_input_paths();
        for want in ["a/a.rs", "a/sub/b.rs", "root.rs", "c/sel_arm.rs"] {
            assert!(paths.contains(want), "{want}: {paths:?}");
        }
        assert!(
            !paths
                .iter()
                .any(|path| path.contains("ruby") || path.contains("d.rs"))
        );
    }

    fn coverage_graph() -> RuleGraph {
        graph(&[
            graph_rule_of_kind("//a:unit_test", "rust_test", &[], &["small"]),
            graph_rule_of_kind("//a:opt_out_test", "rust_test", &[], &["no-coverage"]),
            graph_rule_of_kind(
                "//a:collector_test",
                "sh_test",
                &[],
                &["dx-no-coverage-collector"],
            ),
            graph_rule_of_kind("//a:hand_test", "rust_test", &[], &["manual"]),
            graph_rule_of_kind(
                "//a:nested_test",
                "rust_test",
                &[],
                &["no-sandbox", "resources:nested_bazel:1", "network-consumer"],
            ),
            graph_rule_of_kind("//a:near_test", "rust_test", &[], &["no-coverage-ok"]),
        ])
    }

    fn suite_graph() -> RuleGraph {
        graph(&[
            rule("//a:lib", &["//a:lib.rs"], &[]),
            graph_rule_of_kind("//a:uses_lib", "rust_test", &["//a:lib"], &[]),
            graph_rule_of_kind("//a:manual_lib", "rust_test", &["//a:lib"], &["manual"]),
            graph_rule_of_kind("//a:other", "rust_test", &[], &[]),
            graph_rule_of_kind("//b:far", "sh_test", &[], &[]),
            graph_rule_of_kind("//m:inner", "test_suite", &["//b:far"], &[]),
            graph_rule_of_kind(
                "//m:matrix",
                "test_suite",
                &["//a:uses_lib", "//a:manual_lib", "//a:other", "//m:inner"],
                &[],
            ),
        ])
    }

    fn affected_tests(graph: &RuleGraph, seeds: &[&str]) -> Vec<String> {
        let seeds = strings(seeds);
        graph.affected_tests(&seeds, &graph.affected(&seeds))
    }

    #[test]
    fn an_unchanged_suite_selects_only_its_reached_members() {
        let graph = suite_graph();
        assert_eq!(
            affected_tests(&graph, &["//a:lib"]),
            ["//a:manual_lib", "//a:uses_lib"]
        );
        assert_eq!(affected_tests(&graph, &["//b:far"]), ["//b:far"]);
        assert_eq!(
            graph.tests_of(&strings(&["//m:matrix"])),
            ["//a:manual_lib", "//a:other", "//a:uses_lib", "//b:far"]
        );
    }

    #[test]
    fn a_changed_suite_selects_every_member() {
        let graph = suite_graph();
        let every = ["//a:manual_lib", "//a:other", "//a:uses_lib", "//b:far"];
        assert_eq!(affected_tests(&graph, &["//m:matrix"]), every);
        assert_eq!(affected_tests(&graph, &["//m:all"]), every);
        assert_eq!(affected_tests(&graph, &["//a:lib", "//m/..."]), every);
        assert_eq!(affected_tests(&graph, &["//m:inner"]), ["//b:far"]);
    }

    #[test]
    fn a_tag_suite_selects_its_reached_members_and_filters_by_tag_when_changed() {
        let graph = graph(&[
            rule("//a:lib", &["//a:lib.rs"], &[]),
            graph_rule_of_kind("//a:fast", "rust_test", &["//a:lib"], &[]),
            graph_rule_of_kind("//a:flaky", "rust_test", &["//a:lib"], &["flaky"]),
            graph_rule_of_kind("//a:alone", "rust_test", &[], &[]),
            graph_rule_of_kind(
                "//a:stable",
                "test_suite",
                &["//a:alone", "//a:fast", "//a:flaky"],
                &["-flaky"],
            ),
        ]);
        assert_eq!(
            affected_tests(&graph, &["//a:lib"]),
            ["//a:fast", "//a:flaky"]
        );
        assert_eq!(
            graph.affected_tests(&strings(&["//a:lib"]), &strings(&["//a:stable"])),
            ["//a:fast"]
        );
        assert_eq!(
            affected_tests(&graph, &["//a:stable"]),
            ["//a:alone", "//a:fast"]
        );
    }

    #[test]
    fn coverage_split_sends_opted_out_tests_to_the_plain_list() {
        let graph = coverage_graph();
        let tests = strings(&[
            "//a:unit_test",
            "//a:opt_out_test",
            "//a:collector_test",
            "//a:hand_test",
            "//a:nested_test",
            "//a:near_test",
            "//b:unknown_test",
        ]);
        let (coverage, plain) = graph.coverage_split(&tests);
        assert_eq!(
            coverage,
            ["//a:unit_test", "//a:near_test", "//b:unknown_test"]
        );
        assert_eq!(
            plain,
            [
                "//a:opt_out_test",
                "//a:collector_test",
                "//a:hand_test",
                "//a:nested_test"
            ]
        );
    }

    #[test]
    fn admits_any_applies_the_tag_filter_to_known_tests() {
        let graph = coverage_graph();
        let filter =
            TagFilter::from_options(&strings(&["--test_tag_filters=-network-consumer,-audit"]));
        assert!(!graph.admits_any(&strings(&["//a:nested_test"]), &filter));
        assert!(graph.admits_any(&strings(&["//a:nested_test", "//a:opt_out_test"]), &filter));
        assert!(graph.admits_any(&strings(&["//..."]), &filter));
        assert!(!graph.admits_any(&[], &filter));
    }

    fn shard_graph() -> RuleGraph {
        graph(&[
            graph_rule_of_kind(
                "//gen:schema",
                "proto_library",
                &["//gen:schema.proto"],
                &[],
            ),
            graph_rule_of_kind(
                "//gen:schema_rs",
                "rust_prost_library",
                &["//gen:schema"],
                &[],
            ),
            graph_rule_of_kind("//gen:capnp", "capnproto_library", &["//gen:schema"], &[]),
            graph_rule_of_kind(
                "//gen:held",
                "capnproto_cc_library",
                &["//gen:capnp"],
                &["manual"],
            ),
            graph_rule_of_kind("//gen:bin", "rust_binary", &["//gen:schema_rs"], &[]),
            rule("//gen:untyped_shard", &["//gen:schema"], &[]),
            graph_rule_of_kind(
                "//ext:shard",
                "rust_prost_library",
                &["@@repo+//pkg:schema"],
                &[],
            ),
        ])
    }

    #[test]
    fn deployments_are_the_release_dx_deployment_rules_a_seed_reaches() {
        let graph = graph(&[
            graph_rule_of_kind("//app:bin", "rust_binary", &["//app:main.rs"], &[]),
            graph_rule_of_kind("//app:deploy", "deployment", &["//app:bin"], &["release"]),
            graph_rule_of_kind("//app:staging", "deployment", &["//app:bin"], &[]),
            graph_rule_of_kind(
                "//app:prerelease",
                "deployment",
                &["//app:bin"],
                &["prerelease"],
            ),
            graph_rule_of_kind(
                "//app:notes",
                "deployment",
                &["//app:bin"],
                &["release-notes"],
            ),
            graph_rule_of_kind("//other:deploy", "deployment", &["//other:x"], &[]),
        ]);
        assert_eq!(
            graph.deployments(&strings(&["//app:main.rs"])),
            ["//app:deploy"]
        );
        assert_eq!(graph.deployments(&strings(&["//..."])), ["//app:deploy"]);
        assert_eq!(graph.deployments(&[]), Vec::<String>::new());
    }

    #[test]
    fn reached_of_kind_walks_from_seeds_to_rules_of_the_kind() {
        let graph = shard_graph();
        let seeds = strings(&["//gen:schema"]);
        assert_eq!(
            graph.reached_of_kind(&seeds, |kind| kind == "rust_binary"),
            ["//gen:bin"]
        );
        assert_eq!(
            graph
                .reached_of_kind(&seeds, |kind| kind == "toolchain")
                .len(),
            0
        );
        assert_eq!(
            graph
                .reached_of_kind(&[], |kind| kind == "rust_binary")
                .len(),
            0
        );
    }

    #[test]
    fn readers_of_a_setting_leave_out_rules_named_like_patterns() {
        let graph = graph(&[
            rule(
                "//config:policy_subject",
                &["@@rules_dx+//config:workspace"],
                &[],
            ),
            rule("//config:policy_test", &["//config:policy_subject"], &[]),
            rule("//config:all", &["//config:policy_test"], &[]),
            rule("//config:toolchains_on", &[], &[]),
        ]);
        assert_eq!(
            graph.readers_of(&strings(&["@rules_dx//config:workspace"])),
            ["//config:policy_subject", "//config:policy_test"]
        );
    }

    #[test]
    fn reach_finds_plain_label_seeds_and_expands_patterns() {
        let graph = graph(&[
            rule("//a:lib", &[], &[]),
            rule("//a:t", &["//a:lib"], &[]),
            rule("//a/sub:x", &[], &[]),
            rule("//b:leaf", &[], &[]),
            rule("//c:t", &["//a:t"], &[]),
        ]);
        assert_eq!(
            graph.reach(&strings(&["//b:leaf"])),
            HashSet::from(["//b:leaf"])
        );
        let users_of_lib = HashSet::from(["//a:lib", "//a:t", "//c:t"]);
        assert_eq!(graph.reach(&strings(&["//a:lib"])), users_of_lib);
        assert_eq!(graph.reach(&strings(&["//a:all"])), users_of_lib);
        assert_eq!(
            graph.reach(&strings(&["//a/..."])),
            HashSet::from(["//a:lib", "//a:t", "//a/sub:x", "//c:t"])
        );
    }

    #[test]
    fn shards_are_found_through_a_transitive_chain() {
        let graph = shard_graph();
        let shards = graph.dependents_of_kind("//gen:schema", dx_codegen::is_library_kind);
        assert!(shards.contains(&"//gen:held".to_owned()), "{shards:?}");
        assert_eq!(
            graph.dependents_of_kind("//gen:capnp", dx_codegen::is_library_kind),
            ["//gen:held"]
        );
    }

    #[test]
    fn manual_shards_are_kept() {
        let graph = shard_graph();
        assert_eq!(
            graph.dependents_of_kind("//gen:schema", dx_codegen::is_library_kind),
            ["//gen:held", "//gen:schema_rs"]
        );
    }

    #[test]
    fn non_shard_dependents_are_dropped() {
        let graph = shard_graph();
        let shards = graph.dependents_of_kind("//gen:schema", dx_codegen::is_library_kind);
        for dropped in ["//gen:schema", "//gen:capnp", "//gen:bin"] {
            assert!(
                !shards.contains(&dropped.to_owned()),
                "{dropped}: {shards:?}"
            );
        }
        assert_eq!(
            graph.dependents_of_kind("//gen:schema", |kind| kind == "rust_binary"),
            ["//gen:bin"]
        );
    }

    #[test]
    fn apparent_repo_seeds_reach_canonical_inputs() {
        let graph = shard_graph();
        for label in ["@repo//pkg:schema", "@@repo+//pkg:schema"] {
            assert_eq!(
                graph.dependents_of_kind(label, dx_codegen::is_library_kind),
                ["//ext:shard"],
                "{label}"
            );
        }
        for label in ["@//gen:capnp", "@@//gen:capnp"] {
            assert_eq!(
                graph.dependents_of_kind(label, dx_codegen::is_library_kind),
                ["//gen:held"],
                "{label}"
            );
        }
        assert_eq!(
            graph
                .dependents_of_kind("@other//pkg:schema", dx_codegen::is_library_kind)
                .len(),
            0
        );
    }

    #[test]
    fn apparent_repo_matches_name_forms_only() {
        for repo in ["repo", "repo+", "x+repo", "y++x+repo"] {
            assert!(apparent_repo_matches(repo, "repo"), "{repo}");
        }
        for repo in ["myrepo+", "repo1", "x+repo+", "repo~x", "x~repo"] {
            assert!(!apparent_repo_matches(repo, "repo"), "{repo}");
        }
    }

    #[test]
    fn unknown_labels_have_no_shards() {
        let graph = shard_graph();
        assert_eq!(
            graph
                .dependents_of_kind("//gone:schema", dx_codegen::is_library_kind)
                .len(),
            0
        );
    }

    #[test]
    fn rules_without_a_rule_class_are_never_shards() {
        let graph = shard_graph();
        let shards = graph.dependents_of_kind("//gen:schema", |_| true);
        assert!(
            !shards.contains(&"//gen:untyped_shard".to_owned()),
            "{shards:?}"
        );
        assert!(shards.contains(&"//gen:schema_rs".to_owned()), "{shards:?}");
    }
    #[test]
    fn query_stays_inside_the_workspace_and_keeps_implicit_and_tool_deps() {
        let answer = Answer {
            code: Some(0i32),
            stdout: String::new(),
            argv: RefCell::new(Vec::new()),
        };
        let _unused = RuleGraph::load(Path::new("/w"), &answer, &strings(&["--output_base=/o"]))
            .expect("graph");
        let argv = answer.argv.borrow()[0].clone();
        assert!(argv.contains(&"--keep_going".to_owned()), "{argv:?}");
        for flag in ["--noimplicit_deps", "--notool_deps"] {
            assert!(!argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
        }
        assert!(argv.contains(&"--output_base=/o".to_owned()));
        assert_eq!(argv.last().map(String::as_str), Some("kind('rule', //...)"));
        assert!(!argv.iter().any(|arg| arg.contains("rdeps")), "{argv:?}");
    }
    #[test]
    fn external_repos_in_the_inputs_are_never_followed() {
        let graph = sample();
        assert_eq!(
            graph.affected(&strings(&["//a:a.txt"])),
            ["//a:lib", "//a:t", "//b:t", "//c:m", "//c:t"]
        );
        assert!(
            graph
                .affected(&strings(&["//d:lone"]))
                .contains(&"//d:lone".to_owned())
        );
    }

    fn load_in(module: &str, lines: &[String]) -> (RuleGraph, Vec<String>) {
        let scratch = dx_test_scratch::scratch("dx-resolve-rule-graph-").expect("scratch");
        dx_test_scratch::write(scratch.path(), "MODULE.bazel", module).expect("MODULE.bazel");
        let answer = Answer {
            code: Some(0i32),
            stdout: graph_stdout(lines),
            argv: RefCell::new(Vec::new()),
        };
        let graph = RuleGraph::load(scratch.path(), &answer, &[]).expect("graph");
        let argv = answer.argv.borrow()[0].clone();
        assert!(is_graph_query(&argv), "{argv:?}");
        (graph, argv)
    }

    #[test]
    fn a_rules_dx_root_follows_the_dx_prebuilt_alias_back_to_the_source_built_dx() {
        let (graph, argv) = load_in(
            "module(name = \"rules_dx\")\n",
            &[
                graph_rule_of_kind("//cli/cli:dx", "rust_binary", &["//cli/cli:main.rs"], &[]),
                graph_rule_of_kind("//cli/prebuilt:guard_stub", "cc_binary", &[], &[]),
                graph_rule_of_kind("//go:lint_test", "sh_test", &[HUB_DX], &[]),
                graph_rule_of_kind("//other:t", "sh_test", &["//other:o.txt"], &[]),
                graph_rule_of_kind(
                    HUB_DX,
                    "alias",
                    &[
                        "//cli/prebuilt:guard_stub",
                        "//cli/cli:dx",
                        "@@+dx_prebuilt+dx_prebuilt//:helper",
                    ],
                    &[],
                ),
                graph_rule_of_kind(
                    "@@+dx_prebuilt+dx_prebuilt//:helper",
                    "alias",
                    &["@@other+//:tool"],
                    &[],
                ),
                graph_rule_of_kind(
                    "//lua/private/tools/lock:lua_lock",
                    "rust_binary",
                    &["//lua/private/tools/lock:src/main.rs"],
                    &[],
                ),
                graph_rule_of_kind(
                    HUB_LUA_LOCK,
                    "alias",
                    &[
                        "//cli/prebuilt:guard_stub",
                        "//lua/private/tools/lock:lua_lock",
                    ],
                    &[],
                ),
                graph_rule_of_kind(
                    "//lua/private/tools/lock:lock",
                    "_dx_subcommand",
                    &[HUB_LUA_LOCK],
                    &[],
                ),
                graph_rule_of_kind(
                    "//lua/tests:lock_test",
                    "sh_test",
                    &["//lua/private/tools/lock:lock"],
                    &[],
                ),
                graph_rule_of_kind(
                    "//perl/private/tools/lock:perl_lock",
                    "rust_binary",
                    &["//perl/private/tools/lock:src/main.rs"],
                    &[],
                ),
                graph_rule_of_kind(
                    HUB_PERL_LOCK,
                    "alias",
                    &[
                        "//cli/prebuilt:guard_stub",
                        "//perl/private/tools/lock:perl_lock",
                    ],
                    &[],
                ),
                graph_rule_of_kind(
                    "//perl/private/tools/lock:lock",
                    "_dx_subcommand",
                    &[HUB_PERL_LOCK],
                    &[],
                ),
            ],
        );
        assert_eq!(argv.last().map(String::as_str), Some(ROOT_EXPRESSION));
        assert_eq!(
            graph.affected(&strings(&["//cli/cli:main.rs"])),
            ["//cli/cli:dx", "//go:lint_test"]
        );
        assert_eq!(
            graph.affected(&strings(&["//lua/private/tools/lock:src/main.rs"])),
            [
                "//lua/private/tools/lock:lock",
                "//lua/private/tools/lock:lua_lock",
                "//lua/tests:lock_test"
            ]
        );
        assert_eq!(
            graph.affected(&strings(&["//perl/private/tools/lock:src/main.rs"])),
            [
                "//perl/private/tools/lock:lock",
                "//perl/private/tools/lock:perl_lock"
            ]
        );
        assert_eq!(
            graph.affected_tests(&strings(&["//cli/cli:dx"]), &strings(&["//go:lint_test"])),
            ["//go:lint_test"]
        );
        assert_eq!(
            graph.affected(&strings(&["@@other+//:tool"])),
            Vec::<String>::new()
        );
        assert!(
            !graph.inputs.keys().any(|rule| rule.starts_with('@')),
            "{:?}",
            graph.inputs.keys()
        );
    }

    #[test]
    fn a_consumer_neither_queries_nor_follows_the_dx_prebuilt_hub() {
        let (graph, argv) = load_in(
            "module(name = \"w\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
            &[graph_rule_of_kind("//app:t", "sh_test", &[HUB_DX], &[])],
        );
        assert_eq!(argv.last().map(String::as_str), Some(EXPRESSION));
        assert!(
            !argv.iter().any(|arg| arg.contains("dx_prebuilt")),
            "{argv:?}"
        );
        assert_eq!(
            graph.affected(&strings(&["//cli/cli:dx"])),
            Vec::<String>::new()
        );
        assert_eq!(graph.affected(&strings(&[HUB_DX])), ["//app:t"]);
    }

    #[test]
    fn external_input_seeds_select_their_users_and_rdeps() {
        let full = sample();
        let mut external: Vec<&str> = full.external_inputs().collect();
        external.sort_unstable();
        assert_eq!(external, ["@@android+sdk//:core", "@@ruby+x//:ruby"]);
        assert_eq!(full.affected(&strings(&["@@ruby+x//:ruby"])), ["//b:t"]);
        let small = graph(&[
            rule("//a:lib", &["@@x+//:y"], &[]),
            rule("//a:t", &["//a:lib"], &[]),
            rule("//b:t", &["//b:b.txt"], &[]),
        ]);
        assert_eq!(
            small.affected(&strings(&["@@x+//:y"])),
            ["//a:lib", "//a:t"]
        );
    }

    #[test]
    fn manual_tests_the_graph_reaches_are_selected() {
        let graph = graph(&[
            graph_rule_of_kind("//a:lib", "rust_library", &["//a:a.rs"], &[]),
            graph_rule_of_kind("//a:hand_test", "rust_test", &["//a:lib"], &["manual"]),
            graph_rule_of_kind("//b:other_test", "rust_test", &["//b:b.rs"], &["manual"]),
        ]);
        let seeds = strings(&["//a:a.rs"]);
        assert_eq!(
            graph.affected_tests(&seeds, &graph.affected(&seeds)),
            ["//a:hand_test"]
        );
    }

    #[test]
    fn manual_rules_the_graph_reaches_are_affected() {
        let graph = sample();
        let affected = graph.affected(&strings(&["//a:lib"]));
        assert!(affected.contains(&"//c:m".to_owned()), "{affected:?}");
        assert!(affected.contains(&"//c:t".to_owned()), "{affected:?}");
        assert!(affected.contains(&"//a:t".to_owned()), "{affected:?}");
    }

    #[test]
    fn own_sources_names_matched_rules_without_users_or_manual_rules() {
        let graph = sample();
        assert_eq!(graph.own_sources(&strings(&["//a:lib"])), ["//a:lib"]);
        let package = graph.own_sources(&strings(&["//c:all"]));
        assert!(package.contains(&"//c:t".to_owned()), "{package:?}");
        assert!(!package.contains(&"//c:m".to_owned()), "{package:?}");
        assert!(!package.contains(&"//a:t".to_owned()), "{package:?}");
        assert_eq!(
            graph.own_sources(&strings(&["//a:a.rs", "@@x+//:y"])).len(),
            0
        );
    }

    fn rule_reading(name: &str, inputs: &[&str], attribute: &Value) -> String {
        serde_json::json!({
            "type": "RULE",
            "rule": {"name": name, "ruleInput": inputs, "attribute": [attribute]},
        })
        .to_string()
    }

    #[test]
    fn own_sources_adds_rules_that_read_a_selected_rules_sources() {
        let graph = graph(&[
            rule("//a:lib", &["//a:lib.rs"], &[]),
            rule_reading(
                "//a:unit",
                &["//a:lib"],
                &serde_json::json!({"name": "crate", "stringValue": "//a:lib"}),
            ),
            rule("//a:bin_upstream", &["//a:lib"], &["manual"]),
            rule_reading(
                "//a:bin",
                &["//a:bin_upstream"],
                &serde_json::json!({"name": "upstream", "stringValue": "//a:bin_upstream"}),
            ),
            rule("//a:hint", &["//a:schema.json"], &[]),
            rule_reading(
                "//a:corpus",
                &["//a:hint"],
                &serde_json::json!({
                    "name": "aspect_hints",
                    "selectorList": {"elements": [{"entries": [
                        {"label": "//conditions:default", "stringListValue": ["//a:hint"]},
                    ]}]},
                }),
            ),
            rule_reading(
                "//a:user",
                &["//a:lib"],
                &serde_json::json!({"name": "deps", "stringListValue": ["//a:lib"]}),
            ),
        ]);
        assert_eq!(
            graph.own_sources(&strings(&["//a:lib"])),
            ["//a:lib", "//a:unit"]
        );
        assert_eq!(
            graph.own_sources(&strings(&["//a:bin_upstream"])),
            ["//a:bin"]
        );
        assert_eq!(
            graph.own_sources(&strings(&["//a:hint"])),
            ["//a:corpus", "//a:hint"]
        );
    }

    #[test]
    fn own_sources_follow_generated_files_filegroups_and_aliases() {
        let generated = serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": "//a:gen",
                "ruleClass": "genrule",
                "ruleInput": ["//a:schema.json"],
                "ruleOutput": ["//a:gen.rs"],
            },
        })
        .to_string();
        let written = serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": "//a:write",
                "ruleClass": "write_file",
                "ruleInput": ["//a:template.txt"],
                "ruleOutput": ["//a:written.rs"],
            },
        })
        .to_string();
        let graph = graph(&[
            generated,
            written,
            graph_rule_of_kind("//a:lib", "rust_library", &["//a:gen", "//a:lib.rs"], &[]),
            graph_rule_of_kind("//a:file_user", "rust_library", &["//a:written.rs"], &[]),
            graph_rule_of_kind("//a:lib_alias", "alias", &["//a:lib"], &[]),
            rule_reading(
                "//a:unit",
                &["//a:lib_alias"],
                &serde_json::json!({"name": "crate", "stringValue": "//a:lib_alias"}),
            ),
            graph_rule_of_kind("//a:bin", "rust_binary", &["//a:lib_alias"], &[]),
            graph_rule_of_kind("//a:py_files", "filegroup", &["//a:x.py"], &[]),
            graph_rule_of_kind("//a:py", "py_library", &["//a:py_files"], &[]),
        ]);
        assert_eq!(
            graph.own_sources(&strings(&["//a:gen"])),
            ["//a:gen", "//a:lib", "//a:lib_alias", "//a:unit"]
        );
        assert_eq!(
            graph.own_sources(&strings(&["//a:write"])),
            ["//a:file_user", "//a:write"]
        );
        assert_eq!(
            graph.own_sources(&strings(&["//a:py_files"])),
            ["//a:py", "//a:py_files"]
        );
    }

    #[test]
    fn own_sources_and_direct_users_add_one_hop_of_reverse_dependencies() {
        let graph = graph(&[
            rule("//a:lib", &["//a:lib.rs"], &[]),
            rule_reading(
                "//a:unit",
                &["//a:lib"],
                &serde_json::json!({"name": "crate", "stringValue": "//a:lib"}),
            ),
            rule("//b:bin", &["//a:lib"], &[]),
            rule("//b:app", &["//b:bin"], &[]),
            rule("//b:held", &["//a:lib"], &["manual"]),
            graph_rule_of_kind("//a:lib_alias", "alias", &["//a:lib"], &[]),
            rule("//c:via_alias", &["//a:lib_alias"], &[]),
        ]);
        assert_eq!(
            graph.own_sources_and_direct_users(&strings(&["//a:lib"])),
            [
                "//a:lib",
                "//a:lib_alias",
                "//a:unit",
                "//b:bin",
                "//c:via_alias"
            ]
        );
        assert_eq!(
            graph.own_sources_and_direct_users(&strings(&["//b:app"])),
            ["//b:app"]
        );
    }

    #[test]
    fn near_candidates_are_owners_direct_users_and_same_package_rules() {
        let graph = sample();
        assert_eq!(
            graph.near_test_candidates(&strings(&["//c:m"])),
            ["//c:m", "//c:t"]
        );
        assert_eq!(
            graph.near_test_candidates(&strings(&["//a:lib"])),
            ["//a:lib", "//a:t", "//b:t"],
            "manual users and depth-two users are left out"
        );
        assert_eq!(
            graph.near_test_candidates(&strings(&["//x:gone"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn near_candidates_look_through_aliases_and_include_the_whole_package() {
        let graph = graph(&[
            rule("//a:lib", &["//a:a.rs"], &[]),
            graph_rule_of_kind("//a:lib_alias", "alias", &["//a:lib"], &[]),
            rule("//c:via_alias", &["//a:lib_alias"], &[]),
            rule("//a:sibling", &["//a:other.rs"], &[]),
            rule("//d:far", &["//c:via_alias"], &[]),
        ]);
        assert_eq!(
            graph.near_test_candidates(&strings(&["//a:lib"])),
            ["//a:lib", "//a:lib_alias", "//a:sibling", "//c:via_alias"]
        );
    }

    #[test]
    fn package_scopes_seed_every_rule_they_hold() {
        let graph = sample();
        assert_eq!(graph.affected(&strings(&["//d/..."])), ["//d:lone"]);
        assert_eq!(graph.affected(&strings(&["//e/..."])), Vec::<String>::new());
        assert_eq!(graph.affected(&strings(&["//d:all"])), ["//d:lone"]);
        assert_eq!(graph.affected(&strings(&["//c/..."])), ["//c:m", "//c:t"]);
        assert_eq!(graph.affected(&strings(&["//b:*"])), ["//b:t"]);
    }

    #[test]
    fn owners_are_the_direct_users_of_a_file() {
        let graph = sample();
        assert_eq!(graph.owners_of(&strings(&["//a:a.txt"])), ["//a:lib"]);
        assert_eq!(
            graph.owners_of(&strings(&["//a:nobody.txt"])),
            Vec::<String>::new()
        );
        let owners = strings(&["//a:lib"]);
        assert!(graph.inputs_of(&owners).contains("//a:a.txt"));
    }

    #[test]
    fn an_unattributed_partial_or_failed_result_is_an_error() {
        let line = rule("//a:lib", &[], &[]);
        for code in [3i32, 7i32] {
            for stdout in [String::new(), line.clone()] {
                let failed = Answer {
                    code: Some(code),
                    stdout,
                    argv: RefCell::new(Vec::new()),
                };
                assert!(matches!(
                    RuleGraph::load(Path::new("/w"), &failed, &[]),
                    Err(ResolveError::QueryFailed {
                        label: _label,
                        failure: _failure
                    })
                ));
            }
        }
    }

    #[test]
    fn tool_and_implicit_inputs_select_their_users() {
        let graph = graph(&[
            rule("//tools:gen", &["//tools:gen.py"], &[]),
            rule("//app:g", &["//tools:gen"], &[]),
            rule(
                "//app:r",
                &["//app:r.txt", "@@bazel_tools//tools/cpp:toolchain"],
                &[],
            ),
        ]);
        assert_eq!(
            graph.affected(&strings(&["//tools:gen.py"])),
            ["//app:g", "//tools:gen"]
        );
    }

    #[test]
    fn output_files_link_their_generating_rule_to_consumers() {
        let produced = serde_json::json!({
            "type": "RULE",
            "rule": {
                "name": "//app:g",
                "ruleInput": ["//app:in.txt"],
                "ruleOutput": ["//app:g.txt"],
            }
        })
        .to_string();
        let graph = graph(&[
            produced,
            rule("//app:fg", &["//app:g.txt"], &[]),
            rule("//app:t", &["//app:fg"], &[]),
        ]);
        assert_eq!(
            graph.affected(&strings(&["//app:in.txt"])),
            ["//app:fg", "//app:g", "//app:t"]
        );
    }

    #[test]
    fn unreadable_output_is_a_typed_failure() {
        for bytes in [vec![0xff, 0xfe], b"not json\n".to_vec()] {
            struct Raw(Vec<u8>);
            impl QueryRunner for Raw {
                fn run_query(&self, _: &[String], _: &Path) -> std::io::Result<QueryResult> {
                    Ok(QueryResult {
                        code: Some(0),
                        stdout: self.0.clone(),
                        stderr: Vec::new(),
                    })
                }
            }
            assert!(matches!(
                RuleGraph::load(Path::new("/w"), &Raw(bytes), &[]),
                Err(ResolveError::QueryFailed {
                    label: _label,
                    failure: _failure
                })
            ));
        }
    }

    #[test]
    fn a_missing_bazel_is_a_launch_failure() {
        struct Missing;
        impl QueryRunner for Missing {
            fn run_query(&self, _: &[String], _: &Path) -> std::io::Result<QueryResult> {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no bazel",
                ))
            }
        }
        assert!(matches!(
            RuleGraph::load(Path::new("/w"), &Missing, &[]),
            Err(ResolveError::QueryFailed {
                label: _label,
                failure: _failure
            })
        ));
    }
}
