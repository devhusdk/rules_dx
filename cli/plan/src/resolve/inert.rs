use alloc::collections::BTreeSet;
use std::path::Path;

use dx_families::InertRules;
use serde::Deserialize;

use super::config_scope::names_one_target;
use super::exclude::query_wildcards_and_named;
use super::query::run_partial_query_file;
use super::rule_graph::is_pattern;
use super::{QueryFailure, QueryRunner, ResolveError, ResolvedScope};

const LABEL: &str = "inert targets";

const TEST_SUITE: &str = "test_suite";

const MANUAL: &str = "manual";

const FLAGS: [&str; 7] = [
    "--output=streamed_jsonproto",
    "--proto:rule_classes",
    "--proto:output_rule_attrs=tests,tags",
    "--noproto:rule_inputs_and_outputs",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
];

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

#[derive(Deserialize)]
struct Attribute {
    name: String,
    #[serde(default, rename = "stringListValue")]
    labels: Vec<String>,
}

impl Rule {
    fn list(&self, name: &str) -> &[String] {
        self.attribute
            .iter()
            .find(|attribute| attribute.name == name)
            .map_or(&[], |attribute| attribute.labels.as_slice())
    }

    fn tests(&self) -> &[String] {
        self.list("tests")
    }

    fn manual(&self) -> bool {
        self.list("tags").iter().any(|tag| tag == MANUAL)
    }
}

struct Partition {
    built: Vec<String>,
    inert: Vec<String>,
}

#[inline]
pub fn exclude_inert(
    mut resolved: ResolvedScope,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ResolvedScope, ResolveError> {
    let (Some(wildcards), named) = query_wildcards_and_named(&resolved) else {
        return Ok(resolved);
    };
    let mut expression = format!("kind(rule, {wildcards})");
    if let Some(named) = named {
        expression = format!("({expression} except {named})");
    }
    let result = run_partial_query_file(
        &expression,
        &FLAGS,
        LABEL,
        workspace,
        runner,
        startup_options,
    )?;
    let rules_dx_root = dx_adopt::is_rules_dx_root(workspace);
    let partition = partition(&result.stdout, dx_families::core_inert(), rules_dx_root)?;
    if result.code == Some(0i32) && !partition.built.is_empty() {
        resolved.targets.retain(|target| !is_pattern(target));
        resolved.targets.extend(partition.built);
        resolved.excluded = Vec::new();
    } else {
        resolved.excluded.extend(partition.inert);
    }
    Ok(resolved)
}

fn partition(
    stdout: &[u8],
    inert: &InertRules,
    rules_dx_root: bool,
) -> Result<Partition, ResolveError> {
    let malformed = |detail: String| ResolveError::query(LABEL, QueryFailure::Output { detail });
    let text = core::str::from_utf8(stdout)
        .map_err(|error| malformed(format!("query output is not UTF-8: {error}")))?;
    let mut rules = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let line: Line = serde_json::from_str(line)
            .map_err(|error| malformed(format!("query output is not a target record: {error}")))?;
        rules.extend(line.rule);
    }
    let inert_rules: BTreeSet<&str> = rules
        .iter()
        .filter(|rule| {
            rule.class_key != TEST_SUITE && negatable(rule) && is_inert(rule, inert, rules_dx_root)
        })
        .map(|rule| rule.name.as_str())
        .collect();
    let inert_suite = |rule: &Rule| {
        rule.class_key == TEST_SUITE
            && negatable(rule)
            && !rule.tests().is_empty()
            && rule
                .tests()
                .iter()
                .all(|test| inert_rules.contains(test.as_str()))
    };
    let mut partition = Partition {
        built: Vec::new(),
        inert: Vec::new(),
    };
    for rule in &rules {
        if inert_rules.contains(rule.name.as_str()) || inert_suite(rule) {
            partition.inert.push(rule.name.clone());
        } else if !rule.manual() {
            partition.built.push(rule.name.clone());
        }
    }
    Ok(partition)
}

fn negatable(rule: &Rule) -> bool {
    rule.name.starts_with("//") && names_one_target(&rule.name)
}

fn is_inert(rule: &Rule, inert: &InertRules, rules_dx_root: bool) -> bool {
    match rule.class_key.split_once('%') {
        None => inert.kinds.contains(&rule.class),
        Some((file, _)) => {
            rule_file(file, rules_dx_root).is_some_and(|file| inert.rule_files.contains(&file))
        }
    }
}

fn rule_file(file: &str, rules_dx_root: bool) -> Option<String> {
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
