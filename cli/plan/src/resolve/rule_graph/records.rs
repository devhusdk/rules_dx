use super::links::{LINK_ATTRS, LinkedRule};
use super::{Kind, OPT_IN_TAG, Record, SOURCES_ATTR};
use crate::resolve::checks::CHECK_TAG;
use crate::resolve::{QueryFailure, ResolveError};
use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::fmt;
use core::marker::PhantomData;
use dx_source_stamp::par_map;
use serde::Deserialize;
use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::collections::HashSet;

pub(super) fn is_test_kind(kind: &str) -> bool {
    kind.ends_with("_test")
}

pub(super) fn links(name: &str, input: &str, is_rule_or_output: impl Fn(&str) -> bool) -> bool {
    repo_of(input) != repo_of(name) || is_rule_or_output(input)
}

fn repo_of(label: &str) -> Option<&str> {
    label.split_once("//").map(|(repo, _)| repo)
}

fn record_of(line: &Line<'_>) -> Option<Record> {
    let rule = line.rule.as_ref()?;
    let name = rule.name.text()?.to_owned();
    let rule_file = rule
        .class_key
        .text()
        .and_then(|key| key.split_once('%'))
        .map(|(bzl, _)| bzl);
    let inputs: Vec<Arc<str>> = rule
        .input
        .texts()
        .map(Arc::from)
        .chain(rule_file.filter(|bzl| bzl.starts_with('@')).map(Arc::from))
        .collect();
    let produced = rule.output.texts().map(str::to_owned).collect();
    if name.starts_with('@') {
        return Some(Record {
            apps: Vec::new(),
            aspect_only: Vec::new(),
            name,
            inputs,
            produced,
            manual: false,
            kind: None,
            sets_min_os: false,
            sources_of: Vec::new(),
            upstream: Vec::new(),
        });
    }
    let tags = tags_of(rule);
    if tags.iter().any(|tag| tag == CHECK_TAG) {
        return None;
    }
    let opt_in = tags.iter().any(|tag| tag == OPT_IN_TAG);
    let manual = has_tag(rule, "manual") || opt_in;
    let kind = rule.class.text().map(|class| Kind {
        class: class.to_owned(),
        rule_file: rule_file.map(str::to_owned),
        size: is_test_kind(class).then(|| {
            rule.attribute("size")
                .and_then(|size| size.string_value.text())
                .unwrap_or("medium")
                .to_owned()
        }),
        sources: edge_labels(rule, |edge| edge == SOURCES_ATTR),
        suite: class == "test_suite",
        tags: tags.clone(),
    });
    Some(Record {
        apps: if rule.class.text().is_some_and(is_test_kind) {
            Vec::new()
        } else {
            edge_labels(rule, |edge| edge == "apps")
        },
        aspect_only: if manual && !opt_in {
            aspect_only_inputs(rule)
        } else {
            Vec::new()
        },
        produced,
        upstream: edge_labels(rule, |edge| edge == "upstream"),
        sources_of: edge_labels(rule, |edge| {
            dx_families::source_edges()
                .get(edge)
                .zip(rule.class.text())
                .is_some_and(|(kinds, class)| kinds.contains(class))
        }),
        sets_min_os: rule
            .attribute("sets_min_os")
            .is_some_and(|sets| sets.boolean_value == Some(true)),
        manual,
        kind,
        name,
        inputs,
    })
}

fn lines_of(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

fn not_json(detail: String, expression: &str) -> ResolveError {
    ResolveError::query(expression, QueryFailure::Output { detail })
}

fn raw_inputs(line: &Line<'_>) -> Option<(String, Vec<String>)> {
    let rule = line.rule.as_ref()?;
    let inputs = rule.input.texts().map(str::to_owned).collect();
    Some((rule.name.text()?.to_owned(), inputs))
}

pub(super) fn parse_inputs(
    bytes: &[u8],
    expression: &str,
) -> Result<BTreeMap<String, Vec<String>>, ResolveError> {
    Ok(parse_lines(bytes, expression, raw_inputs)?
        .into_iter()
        .flatten()
        .collect())
}

pub(super) struct Edges {
    pub(super) inputs: Vec<String>,
    pub(super) name: String,
    pub(super) outputs: Vec<String>,
}

#[derive(Default)]
pub(super) struct Graph {
    pub(super) others: Vec<String>,
    pub(super) rules: Vec<Edges>,
}

enum Node {
    Other(String),
    Rule(Edges),
}

fn node_of(line: &Line<'_>) -> Option<Node> {
    if let Some((name, inputs)) = raw_inputs(line) {
        let outputs = line.rule.as_ref()?.output.texts();
        return Some(Node::Rule(Edges {
            inputs,
            name,
            outputs: outputs.map(str::to_owned).collect(),
        }));
    }
    [&line.source_file, &line.generated_file, &line.package_group]
        .into_iter()
        .flatten()
        .find_map(|named| named.name.text())
        .map(|name| Node::Other(name.to_owned()))
}

pub(super) fn parse_graph(bytes: &[u8], expression: &str) -> Result<Graph, ResolveError> {
    let mut graph = Graph::default();
    for node in parse_lines(bytes, expression, node_of)?
        .into_iter()
        .flatten()
    {
        match node {
            Node::Other(name) => graph.others.push(name),
            Node::Rule(edges) => graph.rules.push(edges),
        }
    }
    Ok(graph)
}

fn main_repository_label(label: String) -> String {
    match label.strip_prefix("@@") {
        Some(local) if local.starts_with("//") => local.to_owned(),
        _ => label,
    }
}

fn linked_rule(line: &Line<'_>) -> Option<LinkedRule> {
    let rule = line.rule.as_ref()?;
    Some(LinkedRule {
        class: rule.class.text()?.to_owned(),
        links: edge_labels(rule, |edge| LINK_ATTRS.contains(&edge))
            .into_iter()
            .map(main_repository_label)
            .collect(),
        name: rule.name.text()?.to_owned(),
        outputs: rule.output.texts().map(str::to_owned).collect(),
    })
}

pub(super) fn parse_linked_rules(
    bytes: &[u8],
    expression: &str,
) -> Result<Vec<LinkedRule>, ResolveError> {
    Ok(parse_lines(bytes, expression, linked_rule)?
        .into_iter()
        .flatten()
        .collect())
}

fn platform_list(line: &Line<'_>) -> Option<(String, Vec<String>)> {
    let rule = line.rule.as_ref()?;
    let platforms = rule.attribute("platforms")?.string_list_value.texts();
    Some((
        rule.name.text()?.to_owned(),
        platforms.map(str::to_owned).collect(),
    ))
}

pub(super) fn parse_platform_lists(
    bytes: &[u8],
    expression: &str,
) -> Result<Vec<(String, Vec<String>)>, ResolveError> {
    Ok(parse_lines(bytes, expression, platform_list)?
        .into_iter()
        .flatten()
        .collect())
}

pub(super) fn parse_records(
    bytes: &[u8],
    expression: &str,
) -> Result<Vec<Option<Record>>, ResolveError> {
    parse_lines(bytes, expression, record_of)
}

fn parse_lines<T: Send>(
    bytes: &[u8],
    expression: &str,
    read: impl Fn(&Line<'_>) -> Option<T> + Sync,
) -> Result<Vec<Option<T>>, ResolveError> {
    let text = core::str::from_utf8(bytes)
        .map_err(|_utf8| not_json("query output is not UTF-8".to_owned(), expression))?;
    let lines = lines_of(text);
    let parsed = par_map(&lines, |line| {
        serde_json::from_str::<Line<'_>>(line).map(|line| read(&line))
    });
    let mut records = Vec::with_capacity(parsed.len());
    for entry in parsed {
        records.push(
            entry.map_err(|error| {
                not_json(format!("query output is not JSON: {error}"), expression)
            })?,
        );
    }
    Ok(records)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    #[serde(borrow, default)]
    generated_file: Option<Named<'a>>,
    #[serde(borrow, default)]
    package_group: Option<Named<'a>>,
    #[serde(borrow, default)]
    rule: Option<Rule<'a>>,
    #[serde(borrow, default)]
    source_file: Option<Named<'a>>,
}

#[derive(Deserialize)]
struct Named<'a> {
    #[serde(borrow, default)]
    name: Loose<'a>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule<'a> {
    #[serde(borrow, default)]
    attribute: Option<Vec<Attribute<'a>>>,
    #[serde(borrow, default)]
    name: Loose<'a>,
    #[serde(borrow, default, rename = "ruleClass")]
    class: Loose<'a>,
    #[serde(borrow, default, rename = "ruleClassKey")]
    class_key: Loose<'a>,
    #[serde(borrow, default, rename = "ruleInput")]
    input: Loose<'a>,
    #[serde(borrow, default, rename = "ruleOutput")]
    output: Loose<'a>,
}

impl<'a> Rule<'a> {
    fn attributes(&self) -> impl Iterator<Item = &Attribute<'a>> {
        self.attribute.iter().flatten()
    }

    fn attribute(&self, wanted: &str) -> Option<&Attribute<'a>> {
        self.attributes()
            .find(|attribute| attribute.name.text() == Some(wanted))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attribute<'a> {
    #[serde(default)]
    boolean_value: Option<bool>,
    #[serde(borrow, default)]
    name: Loose<'a>,
    #[serde(borrow, default)]
    selector_list: Option<SelectorList<'a>>,
    #[serde(borrow, default)]
    string_list_value: Loose<'a>,
    #[serde(borrow, default)]
    string_value: Loose<'a>,
    #[serde(borrow, default, rename = "type")]
    type_name: Loose<'a>,
}

#[derive(Deserialize)]
struct SelectorList<'a> {
    #[serde(borrow, default)]
    elements: Option<Vec<Selector<'a>>>,
}

#[derive(Deserialize)]
struct Selector<'a> {
    #[serde(borrow, default)]
    entries: Option<Vec<SelectorEntry<'a>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SelectorEntry<'a> {
    #[serde(borrow, default)]
    string_list_value: Loose<'a>,
    #[serde(borrow, default)]
    string_value: Loose<'a>,
}

fn values<'v>(string_value: &'v Loose<'_>, list: &'v Loose<'_>) -> impl Iterator<Item = &'v str> {
    string_value.text().into_iter().chain(list.texts())
}

#[derive(Default)]
enum Loose<'a> {
    List(Vec<Cow<'a, str>>),
    #[default]
    Other,
    Text(Cow<'a, str>),
}

impl Loose<'_> {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text.as_ref()),
            Self::List(_) | Self::Other => None,
        }
    }

    fn texts(&self) -> impl Iterator<Item = &str> {
        let items: &[Cow<'_, str>] = match self {
            Self::List(items) => items,
            Self::Text(_) | Self::Other => &[],
        };
        items.iter().map(AsRef::as_ref)
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for Loose<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(LooseVisitor(PhantomData))
    }
}

struct LooseVisitor<'a>(PhantomData<&'a ()>);

impl<'de: 'a, 'a> Visitor<'de> for LooseVisitor<'a> {
    type Value = Loose<'a>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("any JSON value")
    }

    fn visit_bool<E: de::Error>(self, _value: bool) -> Result<Self::Value, E> {
        Ok(Loose::Other)
    }

    fn visit_i64<E: de::Error>(self, _value: i64) -> Result<Self::Value, E> {
        Ok(Loose::Other)
    }

    fn visit_u64<E: de::Error>(self, _value: u64) -> Result<Self::Value, E> {
        Ok(Loose::Other)
    }

    fn visit_f64<E: de::Error>(self, _value: f64) -> Result<Self::Value, E> {
        Ok(Loose::Other)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Loose::Other)
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Loose::Other)
    }

    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
        Ok(Loose::Text(Cow::Borrowed(v)))
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(Loose::Text(Cow::Owned(v.to_owned())))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
        Ok(Loose::Text(Cow::Owned(v)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element::<Loose<'a>>()? {
            if let Loose::Text(text) = item {
                items.push(text);
            }
        }
        Ok(Loose::List(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Loose::Other)
    }
}

fn edge_labels(rule: &Rule<'_>, is_edge: impl Fn(&str) -> bool) -> Vec<String> {
    rule.attributes()
        .filter(|attribute| attribute.name.text().is_some_and(&is_edge))
        .flat_map(|attribute| {
            let branches = attribute
                .selector_list
                .iter()
                .flat_map(|selects| selects.elements.iter().flatten())
                .flat_map(|select| select.entries.iter().flatten())
                .flat_map(|entry| values(&entry.string_value, &entry.string_list_value));
            values(&attribute.string_value, &attribute.string_list_value).chain(branches)
        })
        .map(str::to_owned)
        .collect()
}

fn is_aspect_label(attribute: &Attribute<'_>) -> bool {
    let typed = attribute
        .type_name
        .text()
        .is_some_and(|kind| kind == "LABEL" || kind == "LABEL_LIST");
    let private = attribute
        .name
        .text()
        .is_some_and(|name| name.starts_with('$'));
    typed && private
}

fn aspect_only_inputs(rule: &Rule<'_>) -> Vec<Arc<str>> {
    let carried: HashSet<&str> = rule
        .attributes()
        .filter(|attribute| is_aspect_label(attribute))
        .flat_map(|attribute| values(&attribute.string_value, &attribute.string_list_value))
        .collect();
    if carried.is_empty() {
        return Vec::new();
    }
    let inputs: Vec<&str> = rule.input.texts().collect();
    let mut once: HashSet<&str> = HashSet::new();
    let twice: HashSet<&str> = inputs
        .iter()
        .copied()
        .filter(|input| !once.insert(*input))
        .collect();
    inputs
        .into_iter()
        .filter(|input| carried.contains(input) && !twice.contains(input))
        .map(Arc::from)
        .collect()
}

fn tags_of(rule: &Rule<'_>) -> Vec<String> {
    rule.attribute("tags")
        .into_iter()
        .flat_map(|tags| tags.string_list_value.texts())
        .map(str::to_owned)
        .collect()
}

fn has_tag(rule: &Rule<'_>, wanted: &str) -> bool {
    rule.attributes()
        .filter(|attribute| attribute.name.text() == Some("tags"))
        .flat_map(|attribute| attribute.string_list_value.texts())
        .any(|tag| {
            tag.split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .any(|word| word == wanted)
        })
}
