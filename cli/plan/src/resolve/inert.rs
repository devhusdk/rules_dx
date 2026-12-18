use alloc::collections::BTreeSet;
use std::path::Path;

use dx_families::InertRules;
use serde::Deserialize;

use super::config_scope::names_one_target;
use super::exclude::query_wildcards_and_named;
use super::query::run_partial_query_file;
use super::{Memoized, QueryFailure, QueryRunner, ResolveError, ResolvedScope};

const LABEL: &str = "inert targets";

const TEST_SUITE: &str = "test_suite";

const FLAGS: [&str; 7] = [
    "--output=streamed_jsonproto",
    "--proto:rule_classes",
    "--proto:output_rule_attrs=tests",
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
    fn tests(&self) -> &[String] {
        self.attribute
            .iter()
            .find(|attribute| attribute.name == "tests")
            .map_or(&[], |attribute| attribute.labels.as_slice())
    }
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
        &Memoized(runner),
        startup_options,
    )?;
    let rules_dx_root = dx_adopt::is_rules_dx_root(workspace);
    let inert = inert_rules(&result.stdout, dx_families::core_inert(), rules_dx_root)?;
    resolved.excluded.extend(inert);
    Ok(resolved)
}

fn inert_rules(
    stdout: &[u8],
    inert: &InertRules,
    rules_dx_root: bool,
) -> Result<Vec<String>, ResolveError> {
    let malformed = |detail: String| ResolveError::query(LABEL, QueryFailure::Output { detail });
    let text = core::str::from_utf8(stdout)
        .map_err(|error| malformed(format!("query output is not UTF-8: {error}")))?;
    let mut found = Vec::new();
    let mut suites = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let line: Line = serde_json::from_str(line)
            .map_err(|error| malformed(format!("query output is not a target record: {error}")))?;
        let Some(rule) = line.rule else {
            continue;
        };
        if !rule.name.starts_with("//") || !names_one_target(&rule.name) {
            continue;
        }
        if rule.class_key == TEST_SUITE {
            suites.push(rule);
        } else if is_inert(&rule, inert, rules_dx_root) {
            found.push(rule.name);
        }
    }
    let inert_tests: BTreeSet<&str> = found.iter().map(String::as_str).collect();
    let suites: Vec<String> = suites
        .into_iter()
        .filter(|suite| {
            !suite.tests().is_empty()
                && suite
                    .tests()
                    .iter()
                    .all(|test| inert_tests.contains(test.as_str()))
        })
        .map(|suite| suite.name)
        .collect();
    found.extend(suites);
    Ok(found)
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
