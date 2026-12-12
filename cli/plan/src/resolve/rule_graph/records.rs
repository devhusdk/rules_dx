use super::{Kind, OPT_IN_TAG, Record, SOURCE_EDGES};
use crate::resolve::graph_cache::par_map;
use crate::resolve::{QueryFailure, ResolveError};
use serde_json::Value;

pub(super) fn is_test_kind(kind: &str) -> bool {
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
            upstream: Vec::new(),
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
        reads: edge_labels(rule, &SOURCE_EDGES),
        upstream: edge_labels(rule, &["upstream"]),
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

pub(super) fn parse_records(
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
                QueryFailure::Output {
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

fn edge_labels(rule: &Value, edges: &[&str]) -> Vec<String> {
    let attributes = rule.get("attribute").and_then(Value::as_array);
    attributes
        .into_iter()
        .flatten()
        .filter(|attribute| {
            attribute
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| edges.contains(&name))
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
