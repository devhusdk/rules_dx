use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_families::InertRules;
use serde::Deserialize;

use super::checks::{Checks, Noted};
use super::config_scope::names_one_target;
use super::exclude::covered;
use super::placed::{Holder, Holders, Links, Placed, read_attributes};
use super::query::run_partial_query_file;
use super::rule_graph::{is_pattern, is_rules_dx_root};
use super::{QueryFailure, QueryResult, QueryRunner, ResolveError, ResolvedScope, quote_set};

const LABEL: &str = "inert targets";

const TEST_SUITE: &str = "test_suite";

const TEST_CLASS_SUFFIX: &str = "_test";

const OWN_ATTRIBUTES: [&str; 4] = ["owner", "tags", "target", "tests"];

const DATA: &str = "data";

const UPSTREAM: &str = "upstream";

const TRANSLATIONS: &str = "translations";

const LINK_ATTRIBUTES: [&str; 2] = [DATA, UPSTREAM];

const NO_INPUTS: &str = "--noproto:rule_inputs_and_outputs";

const WITH_INPUTS: &str = "--proto:rule_inputs_and_outputs";

const FLAGS: [&str; 5] = [
    "--output=streamed_jsonproto",
    "--proto:rule_classes",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Inert {
    no_test_rules: bool,
    rules: BTreeSet<String>,
    suites: BTreeMap<String, Vec<String>>,
    tests: BTreeSet<String>,
}

impl Inert {
    #[must_use]
    #[inline]
    pub fn without_tests(&self) -> Self {
        Self {
            no_test_rules: self.no_test_rules,
            rules: self.rules.difference(&self.tests).cloned().collect(),
            suites: BTreeMap::new(),
            tests: BTreeSet::new(),
        }
    }

    #[must_use]
    #[inline]
    pub const fn no_test_rules(&self) -> bool {
        self.no_test_rules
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
    #[serde(default, rename = "ruleInput")]
    inputs: Vec<String>,
}

impl Rule {
    fn attribute(&self, wanted: &str) -> Option<&Attribute> {
        self.attribute
            .iter()
            .find(|attribute| attribute.name == wanted)
    }

    fn held(&self, holder: &Holder<'_>) -> impl Iterator<Item = &str> {
        self.attribute
            .iter()
            .filter(|attribute| holder.holds(&attribute.name))
            .flat_map(|attribute| attribute.list.iter().chain(&attribute.text))
            .map(String::as_str)
    }

    fn translations(&self) -> impl Iterator<Item = &str> {
        self.attribute(TRANSLATIONS)
            .into_iter()
            .flat_map(|translations| &translations.list)
            .map(String::as_str)
    }

    fn tags(&self) -> BTreeSet<&str> {
        self.attribute("tags")
            .into_iter()
            .flat_map(|tags| &tags.list)
            .map(String::as_str)
            .collect()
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

fn attributes_flag(more: &[&'static str]) -> String {
    let names: Vec<&str> = OWN_ATTRIBUTES
        .into_iter()
        .chain(read_attributes())
        .chain(more.iter().copied())
        .collect();
    format!("--proto:output_rule_attrs={}", names.join(","))
}

fn query_rules(
    patterns: &[String],
    (inputs, more): (&str, &[&'static str]),
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<QueryResult, ResolveError> {
    let attributes = attributes_flag(more);
    let flags: Vec<&str> = FLAGS
        .into_iter()
        .chain([inputs, attributes.as_str()])
        .collect();
    run_partial_query_file(
        &format!("kind(rule, set({}))", quote_set(patterns)),
        &flags,
        LABEL,
        workspace,
        runner,
        startup_options,
    )
}

pub(super) fn query_listed(
    patterns: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Placed, ResolveError> {
    if patterns.is_empty() {
        return Ok(Placed::default());
    }
    let result = query_rules(
        patterns,
        (WITH_INPUTS, &LINK_ATTRIBUTES),
        workspace,
        runner,
        startup_options,
    )?;
    let rules_dx_root = is_rules_dx_root(workspace)?;
    let mut holders = Holders::default();
    for rule in rules(&result.stdout)? {
        let rule = rule?;
        let tags = rule.tags();
        let holder = Holder {
            class: &rule.class,
            inert: is_inert(
                &rule.class,
                &rule.class_key,
                dx_families::core_inert(),
                rules_dx_root,
            ),
            name: &rule.name,
            tags: &tags,
        };
        holders.note_translations(rule.translations());
        holders.note_listed(
            &holder,
            rule.held(&holder),
            &Links {
                data: rule
                    .attribute(DATA)
                    .map_or(&[][..], |data| data.list.as_slice()),
                inputs: &rule.inputs,
                upstream: rule
                    .attribute(UPSTREAM)
                    .and_then(|upstream| upstream.text.as_deref()),
            },
        );
    }
    Ok(holders.placed(result.code == Some(0i32)))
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
    let result = query_rules(
        patterns,
        (NO_INPUTS, &[]),
        workspace,
        runner,
        startup_options,
    )?;
    let rules_dx_root = is_rules_dx_root(workspace)?;
    let (mut inert, mut checks, holders) = read_rules(&result.stdout, rules_dx_root)?;
    checks.hold(&holders);
    let loaded = result.code == Some(0i32);
    inert.no_test_rules &= loaded;
    if !loaded {
        checks.find_unsure(workspace, runner, startup_options)?;
    }
    Ok(RuleFacts {
        checks,
        inert,
        placed: holders.placed(loaded),
    })
}

#[inline]
pub fn settled_files(records: &[u8]) -> Result<BTreeSet<String>, ResolveError> {
    let (_, mut checks, holders) = read_rules(records, true)?;
    checks.hold(&holders);
    Ok(checks.settled_files())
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

fn malformed(detail: String) -> ResolveError {
    ResolveError::query(LABEL, QueryFailure::Output { detail })
}

fn rules(stdout: &[u8]) -> Result<impl Iterator<Item = Result<Rule, ResolveError>>, ResolveError> {
    let text = core::str::from_utf8(stdout)
        .map_err(|error| malformed(format!("query output is not UTF-8: {error}")))?;
    Ok(text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| {
            serde_json::from_str(line)
                .map(|line: Line| line.rule)
                .map_err(|error| malformed(format!("query output is not a target record: {error}")))
                .transpose()
        }))
}

fn read_rules(
    stdout: &[u8],
    rules_dx_root: bool,
) -> Result<(Inert, Checks, Holders), ResolveError> {
    let mut inert = Inert {
        no_test_rules: true,
        ..Inert::default()
    };
    let mut checks = Checks::default();
    let mut holders = Holders::default();
    for rule in rules(stdout)? {
        let rule = rule?;
        inert.no_test_rules &= !is_test_rule(&rule);
        let string = |wanted: &str| rule.attribute(wanted)?.text.as_deref();
        let noted = Noted {
            name: &rule.name,
            owner: string("owner"),
            tags: rule.tags(),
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
            inert: inert.contains(&rule.name),
            name: &rule.name,
            tags: &noted.tags,
        };
        holders.note_translations(rule.translations());
        holders.note(
            &holder,
            rule.held(&holder),
            rule.inputs.iter().map(String::as_str),
        );
    }
    Ok((inert, checks, holders))
}

fn is_test_rule(rule: &Rule) -> bool {
    rule.class_key == TEST_SUITE || rule.class.ends_with(TEST_CLASS_SUFFIX)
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
