use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_families::InertRules;
use serde::Deserialize;

use super::checks::{Checks, Noted};
use super::config_scope::names_one_target;
use super::exclude::covered;
use super::placed::{Holder, Holders, Placed, read_attributes};
use super::query::run_partial_query_file;
use super::rule_graph::{is_pattern, is_rules_dx_root};
use super::{QueryFailure, QueryRunner, ResolveError, ResolvedScope, quote_set};

const LABEL: &str = "inert targets";

const TEST_SUITE: &str = "test_suite";

const TEST_CLASS_SUFFIX: &str = "_test";

const OWN_ATTRIBUTES: [&str; 4] = ["owner", "tags", "target", "tests"];

const FLAGS: [&str; 6] = [
    "--output=streamed_jsonproto",
    "--proto:rule_classes",
    "--noproto:rule_inputs_and_outputs",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Inert {
    rules: BTreeSet<String>,
    suites: BTreeMap<String, Vec<String>>,
    tests: BTreeSet<String>,
}

impl Inert {
    #[must_use]
    #[inline]
    pub fn without_tests(&self) -> Self {
        Self {
            rules: self.rules.difference(&self.tests).cloned().collect(),
            suites: BTreeMap::new(),
            tests: BTreeSet::new(),
        }
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.rules.contains(name)
    }

    pub(crate) fn note(
        &mut self,
        name: &str,
        (class, class_key): (&str, &str),
        tests: Vec<String>,
        rules_dx_root: bool,
    ) {
        if !name.starts_with("//") || !names_one_target(name) {
            return;
        }
        if class_key == TEST_SUITE {
            drop(self.suites.insert(name.to_owned(), tests));
        } else if is_inert(class, class_key, dx_families::core_inert(), rules_dx_root) {
            let _inert = self.rules.insert(name.to_owned());
            if class.ends_with(TEST_CLASS_SUFFIX) {
                let _test = self.tests.insert(name.to_owned());
            }
        }
    }
}

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    rule: Option<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    name: String,
    #[serde(rename = "ruleClass")]
    class: String,
    #[serde(default, rename = "ruleClassKey")]
    class_key: String,
    #[serde(default)]
    attribute: Vec<Attribute>,
}

impl Rule {
    fn attribute(&self, wanted: &str) -> Option<&Attribute> {
        self.attribute
            .iter()
            .find(|attribute| attribute.name == wanted)
    }
}

#[derive(Deserialize)]
struct Attribute {
    name: String,
    #[serde(default, rename = "stringListValue")]
    list: Vec<String>,
    #[serde(default, rename = "stringValue")]
    text: Option<String>,
}

#[derive(Default)]
pub(super) struct RuleFacts {
    pub(super) checks: Checks,
    pub(super) inert: Inert,
    pub(super) placed: Placed,
}

fn attributes_flag() -> String {
    let names: Vec<&str> = OWN_ATTRIBUTES
        .into_iter()
        .chain(read_attributes())
        .collect();
    format!("--proto:output_rule_attrs={}", names.join(","))
}

pub(super) fn query_inert(
    patterns: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<RuleFacts, ResolveError> {
    if patterns.is_empty() {
        return Ok(RuleFacts::default());
    }
    let attributes = attributes_flag();
    let flags: Vec<&str> = FLAGS.into_iter().chain([attributes.as_str()]).collect();
    let result = run_partial_query_file(
        &format!("kind(rule, set({}))", quote_set(patterns)),
        &flags,
        LABEL,
        workspace,
        runner,
        startup_options,
    )?;
    let rules_dx_root = is_rules_dx_root(workspace)?;
    let (inert, mut checks, holders) = read_rules(&result.stdout, rules_dx_root)?;
    checks.hold(&holders);
    let loaded = result.code == Some(0i32);
    if !loaded {
        checks.find_unsure(workspace, runner, startup_options)?;
    }
    Ok(RuleFacts {
        checks,
        inert,
        placed: holders.placed(loaded),
    })
}

#[must_use]
#[inline]
pub fn exclude_inert(mut resolved: ResolvedScope, inert: &Inert) -> ResolvedScope {
    let (patterns, named): (Vec<String>, Vec<String>) = resolved
        .targets
        .iter()
        .filter(|target| !resolved.kept.contains(target))
        .cloned()
        .partition(|target| is_pattern(target));
    let left_out: Vec<String> = resolved
        .excluded
        .iter()
        .chain(&named)
        .chain(&resolved.kept)
        .cloned()
        .collect();
    let in_scope = |name: &String| covered(&patterns, name) && !covered(&left_out, name);
    let rules: BTreeSet<&String> = inert.rules.iter().filter(|name| in_scope(name)).collect();
    let suites: Vec<String> = inert
        .suites
        .iter()
        .filter(|(name, tests)| {
            in_scope(name) && !tests.is_empty() && tests.iter().all(|test| rules.contains(test))
        })
        .map(|(name, _)| name.clone())
        .collect();
    resolved.excluded.extend(rules.into_iter().cloned());
    resolved.excluded.extend(suites);
    resolved
}

fn read_rules(
    stdout: &[u8],
    rules_dx_root: bool,
) -> Result<(Inert, Checks, Holders), ResolveError> {
    let malformed = |detail: String| ResolveError::query(LABEL, QueryFailure::Output { detail });
    let text = core::str::from_utf8(stdout)
        .map_err(|error| malformed(format!("query output is not UTF-8: {error}")))?;
    let mut inert = Inert::default();
    let mut checks = Checks::default();
    let mut holders = Holders::default();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let line: Line = serde_json::from_str(line)
            .map_err(|error| malformed(format!("query output is not a target record: {error}")))?;
        let Some(rule) = line.rule else {
            continue;
        };
        let tags: BTreeSet<&str> = rule
            .attribute("tags")
            .into_iter()
            .flat_map(|tags| &tags.list)
            .map(String::as_str)
            .collect();
        let string = |wanted: &str| rule.attribute(wanted)?.text.as_deref();
        let noted = Noted {
            name: &rule.name,
            owner: string("owner"),
            tags,
            target: string("target"),
        };
        if checks.note(&noted).map_err(malformed)? {
            continue;
        }
        let tests = rule
            .attribute("tests")
            .map(|tests| tests.list.clone())
            .unwrap_or_default();
        inert.note(
            &rule.name,
            (&rule.class, &rule.class_key),
            tests,
            rules_dx_root,
        );
        let holder = Holder {
            class: &rule.class,
            class_key: &rule.class_key,
            inert: inert.contains(&rule.name),
            name: &rule.name,
            rules_dx_root,
            tags: &noted.tags,
        };
        holders.note(
            &holder,
            rule.attribute
                .iter()
                .filter(|attribute| holder.holds(&attribute.name))
                .flat_map(|attribute| attribute.list.iter().chain(&attribute.text))
                .map(String::as_str),
        );
    }
    Ok((inert, checks, holders))
}

fn is_inert(class: &str, class_key: &str, inert: &InertRules, rules_dx_root: bool) -> bool {
    match class_key.split_once('%') {
        None => inert.kinds.contains(class),
        Some((file, _)) => {
            rule_file(file, rules_dx_root).is_some_and(|file| inert.rule_files.contains(&file))
        }
    }
}

pub(super) fn rule_file(file: &str, rules_dx_root: bool) -> Option<String> {
    let (repo, path) = file.split_once("//")?;
    let module = if repo.is_empty() {
        rules_dx_root.then_some("rules_dx")?
    } else {
        let (module, version) = repo.strip_prefix("@@")?.split_once('+')?;
        if version.contains('+') {
            return None;
        }
        module
    };
    Some(if module == "rules_dx" {
        format!("//{path}")
    } else {
        format!("@{module}//{path}")
    })
}

#[cfg(test)]
#[path = "inert_tests.rs"]
mod tests;
