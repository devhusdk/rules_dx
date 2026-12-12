use dx_codegen::quote_label;
use dx_plan::resolve::{QueryFailure, QueryRunner, ResolveError, SelectionContext};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(crate) const SUPPORTED_CASE_KINDS: [&str; 2] = ["rust_test", "_rust_forward_test"];
const NATIVE_KIND: &str = "native_test";
const RULE_ATTRS: &str = "--proto:output_rule_attrs=src,upstream,use_libtest_harness";

struct QueriedRule {
    harness_off: bool,
    kind: String,
    name: String,
    src: Option<String>,
    upstream: Option<String>,
}

pub(crate) fn last_test_filter(options: &[String]) -> Option<String> {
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

pub(crate) fn tests_expression(targets: &[String]) -> Option<String> {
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

pub(crate) fn rust_filter_args(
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
    let expr = format!(
        "let tests = {tests} + labels(upstream, {tests}) in $tests + labels(src, $tests) + labels(upstream, labels(src, $tests))"
    );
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
    let all_rust = selects_only_rust(&rules);
    let harness_off = rules.iter().any(|rule| rule.harness_off);
    if !all_rust || harness_off {
        return Ok(Vec::new());
    }
    Ok(vec![format!("--test_arg={filter}")])
}

fn selects_only_rust(rules: &[QueriedRule]) -> bool {
    let by_name: HashMap<&str, &QueriedRule> = rules
        .iter()
        .map(|rule| (rule.name.as_str(), rule))
        .collect();
    let hidden: HashSet<&str> = rules
        .iter()
        .flat_map(|rule| [rule.upstream.as_deref(), rule.src.as_deref()])
        .flatten()
        .collect();
    let mut kinds = rules
        .iter()
        .filter(|rule| !hidden.contains(rule.name.as_str()))
        .map(|rule| effective_kind(rule, &by_name))
        .peekable();
    kinds.peek().is_some() && kinds.all(|kind| SUPPORTED_CASE_KINDS.contains(&kind))
}

fn effective_kind<'a>(rule: &'a QueriedRule, by_name: &HashMap<&str, &'a QueriedRule>) -> &'a str {
    let native = if rule.kind == NATIVE_KIND {
        Some(rule)
    } else {
        rule.upstream
            .as_deref()
            .and_then(|upstream| by_name.get(upstream).copied())
            .filter(|upstream| upstream.kind == NATIVE_KIND)
    };
    native
        .and_then(|found| found.src.as_deref())
        .and_then(|src| by_name.get(src))
        .map_or(rule.kind.as_str(), |wrapped| wrapped.kind.as_str())
}

fn has_false_branch(value: &Value) -> bool {
    match *value {
        Value::Object(ref fields) => fields.iter().any(|(key, inner)| {
            (key == "booleanValue" && inner.as_bool() == Some(false)) || has_false_branch(inner)
        }),
        Value::Array(ref items) => items.iter().any(has_false_branch),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

fn parse_rules(stdout: &[u8]) -> Vec<QueriedRule> {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| {
            let target: Value = serde_json::from_str(line).ok()?;
            let rule = target.get("rule")?;
            let attribute = |wanted: &str| {
                rule.get("attribute")?
                    .as_array()?
                    .iter()
                    .find(|candidate| candidate.get("name").and_then(Value::as_str) == Some(wanted))
            };
            Some(QueriedRule {
                harness_off: attribute("use_libtest_harness").is_some_and(has_false_branch),
                kind: rule.get("ruleClass")?.as_str()?.to_owned(),
                name: rule.get("name")?.as_str()?.to_owned(),
                src: attribute("src")
                    .and_then(|found| found.get("stringValue")?.as_str())
                    .map(str::to_owned),
                upstream: attribute("upstream")
                    .and_then(|found| found.get("stringValue")?.as_str())
                    .map(str::to_owned),
            })
        })
        .collect()
}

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
        let rule = |attribute: Value| {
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

    fn rule_line(name: &str, kind: &str, attrs: &[(&str, &str)]) -> String {
        let attribute: Vec<_> = attrs
            .iter()
            .map(|(key, value)| serde_json::json!({"name": key, "stringValue": value}))
            .collect();
        format!(
            "{}\n",
            serde_json::json!({"rule": {"name": name, "ruleClass": kind, "attribute": attribute}})
        )
    }

    fn only_rust(lines: &[String]) -> bool {
        selects_only_rust(&parse_rules(lines.concat().as_bytes()))
    }

    fn native_over(src: &str, src_kind: &str) -> Vec<String> {
        vec![
            rule_line(
                "//a:n",
                "_native_forward_test",
                &[("upstream", "//a:n_upstream")],
            ),
            rule_line("//a:n_upstream", NATIVE_KIND, &[("src", src)]),
            rule_line(src, src_kind, &[]),
        ]
    }

    #[test]
    fn a_native_test_over_a_rust_test_counts_as_rust() {
        assert!(only_rust(&native_over("//a:r", "rust_test")));
        assert!(only_rust(&native_over("//a:r", "_rust_forward_test")));
    }

    #[test]
    fn a_native_test_over_a_shell_binary_does_not_count_as_rust() {
        assert!(!only_rust(&native_over("//a:s", "sh_binary")));
        assert!(!only_rust(&[
            rule_line(
                "//a:n",
                "_native_forward_test",
                &[("upstream", "//a:n_upstream")]
            ),
            rule_line("//a:n_upstream", NATIVE_KIND, &[("src", "//a:tool.sh")]),
        ]));
    }

    #[test]
    fn a_mix_of_rust_and_other_tests_keeps_the_rust_only_rule() {
        let mut mixed = native_over("//a:r", "rust_test");
        mixed.push(rule_line("//a:c", "cc_test", &[]));
        assert!(!only_rust(&mixed));
        let mut rust = native_over("//a:r", "rust_test");
        rust.push(rule_line("//a:plain", "rust_test", &[]));
        assert!(only_rust(&rust));
    }
}
