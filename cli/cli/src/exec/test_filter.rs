#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::strings;

    #[test]
    fn last_test_filter_reads_both_forms_and_keeps_the_last() {
        assert_eq!(last_test_filter(&strings(&["--jobs=2"])), None);
        assert_eq!(
            last_test_filter(&strings(&["--test_filter=slots"])).as_deref(),
            Some("slots")
        );
        assert_eq!(
            last_test_filter(&strings(&["--test_filter", "a", "--test_filter=b"])).as_deref(),
            Some("b")
        );
        assert_eq!(
            last_test_filter(&strings(&["--test_filter=b", "--test_filter", "a"])).as_deref(),
            Some("a")
        );
        assert_eq!(last_test_filter(&strings(&["--test_filter="])), None);
        assert_eq!(last_test_filter(&strings(&["--test_filter"])), None);
    }

    #[test]
    fn tests_expression_subtracts_negative_patterns() {
        assert_eq!(
            tests_expression(&strings(&["//a/...", "//b:t", "-//a/skip/..."])).as_deref(),
            Some("tests(\"//a/...\" + \"//b:t\" - \"//a/skip/...\")")
        );
        assert_eq!(tests_expression(&strings(&["-//a/..."])), None);
    }

    #[test]
    fn a_select_with_any_false_branch_turns_the_harness_off() {
        let rule = |attribute: serde_json::Value| {
            format!(
                "{}\n",
                serde_json::json!({"rule": {"name": "//a:t", "ruleClass": "rust_test", "attribute": [attribute]}})
            )
        };
        let selected = |branches: [bool; 2]| {
            let entries: Vec<_> = branches
                .iter()
                .map(|value| serde_json::json!({"label": "//c", "booleanValue": value}))
                .collect();
            rule(
                serde_json::json!({"name": "use_libtest_harness", "selectorList": {"elements": [{"entries": entries}]}}),
            )
        };
        let plain = rule(serde_json::json!({"name": "use_libtest_harness", "booleanValue": true}));
        let harness_off = |stdout: &str| parse_rules(stdout.as_bytes())[0].harness_off;
        assert!(harness_off(&selected([true, false])));
        assert!(!harness_off(&selected([true, true])));
        assert!(!harness_off(&plain));
    }
}

use std::collections::HashSet;
use std::path::Path;
use dx_codegen::quote_label;
use dx_plan::resolve::{QueryFailure, QueryRunner, ResolveError, SelectionContext};

pub(in crate) const SUPPORTED_CASE_KINDS: [&str; 2] = ["rust_test", "_rust_forward_test"];
const RULE_ATTRS: &str = "--proto:output_rule_attrs=upstream,use_libtest_harness";

struct QueriedRule {
    name: String,
    kind: String,
    upstream: Option<String>,
    harness_off: bool,
}

pub(in crate) fn last_test_filter(options: &[String]) -> Option<String> {
    let mut found = None;
    let mut index = 0;
    while let Some(arg) = options.get(index) {
        if let Some(value) = arg.strip_prefix("--test_filter=") {
            found = Some(value.to_owned());
        } else if arg == "--test_filter" {
            found = options.get(index.saturating_add(1)).cloned();
            index = index.saturating_add(1);
        }
        index = index.saturating_add(1);
    }
    found.filter(|value| !value.is_empty())
}

pub(in crate) fn tests_expression(targets: &[String]) -> Option<String> {
    let mut include = Vec::new();
    let mut exclude = Vec::new();
    for target in targets {
        match target.strip_prefix('-') {
            Some(negative) => exclude.push(quote_label(negative)),
            None => include.push(quote_label(target)),
        }
    }
    if include.is_empty() {
        return None;
    }
    let mut expr = include.join(" + ");
    for negative in exclude {
        expr.push_str(" - ");
        expr.push_str(&negative);
    }
    Some(format!("tests({expr})"))
}

pub(in crate) fn rust_filter_args(
    options: &[String],
    targets: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    selection: &SelectionContext,
) -> Result<Vec<String>, ResolveError> {
    let Some(filter) = last_test_filter(options) else {
        return Ok(Vec::new());
    };
    let Some(tests) = tests_expression(targets) else {
        return Ok(Vec::new());
    };
    let expr = format!("{tests} + labels(upstream, {tests})");
    let argv = selection
        .unconfigured_view()
        .selection_argv(
            "query",
            &[
                "--output=streamed_jsonproto".to_owned(),
                RULE_ATTRS.to_owned(),
                "--noproto:rule_inputs_and_outputs".to_owned(),
                "--noproto:locations".to_owned(),
                "--noproto:instantiation_stack".to_owned(),
            ],
            &expr,
        )
        .map_err(|error| {
            ResolveError::query(
                &expr,
                QueryFailure::Prepare {
                    detail: error.to_string(),
                },
            )
        })?;
    let label = format!("bazel query {expr}");
    let result = ResolveError::run(runner, &argv, workspace, &label)?;
    let rules = parse_rules(&result.stdout);
    let upstreams: HashSet<&str> = rules
        .iter()
        .filter_map(|rule| rule.upstream.as_deref())
        .collect();
    let mut kinds = rules
        .iter()
        .filter(|rule| !upstreams.contains(rule.name.as_str()))
        .map(|rule| rule.kind.as_str())
        .peekable();
    let all_rust = kinds.peek().is_some() && kinds.all(|kind| SUPPORTED_CASE_KINDS.contains(&kind));
    let harness_off = rules.iter().any(|rule| rule.harness_off);
    if !all_rust || harness_off {
        return Ok(Vec::new());
    }
    Ok(vec![format!("--test_arg={filter}")])
}

fn has_false_branch(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, inner)| {
            (key == "booleanValue" && inner.as_bool() == Some(false)) || has_false_branch(inner)
        }),
        serde_json::Value::Array(items) => items.iter().any(has_false_branch),
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_) => false,
    }
}

fn parse_rules(stdout: &[u8]) -> Vec<QueriedRule> {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| {
            let target: serde_json::Value = serde_json::from_str(line).ok()?;
            let rule = target.get("rule")?;
            let attribute = |wanted: &str| {
                rule.get("attribute")?.as_array()?.iter().find(|attribute| {
                    attribute.get("name").and_then(serde_json::Value::as_str) == Some(wanted)
                })
            };
            Some(QueriedRule {
                name: rule.get("name")?.as_str()?.to_owned(),
                kind: rule.get("ruleClass")?.as_str()?.to_owned(),
                upstream: attribute("upstream")
                    .and_then(|attribute| attribute.get("stringValue")?.as_str())
                    .map(str::to_owned),
                harness_off: attribute("use_libtest_harness").is_some_and(has_false_branch),
            })
        })
        .collect()
}
