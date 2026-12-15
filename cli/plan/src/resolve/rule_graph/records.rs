use super::{Kind, OPT_IN_TAG, Record, SOURCE_EDGES};
use crate::resolve::graph_cache::par_map;
use crate::resolve::{QueryFailure, ResolveError};
use alloc::borrow::Cow;
use alloc::sync::Arc;
use core::fmt;
use core::marker::PhantomData;
use serde::Deserialize;
use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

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

pub(super) fn links(name: &str, input: &str, is_rule_or_output: impl Fn(&str) -> bool) -> bool {
    repo_of(input) != repo_of(name) || is_rule_or_output(input)
}

fn repo_of(label: &str) -> Option<&str> {
    label.split_once("//").map(|(repo, _)| repo)
}

fn digest_of(rule: &Rule<'_>) -> Option<String> {
    let hash = |name: &str| rule.attribute(name).and_then(|found| found.string_value.text());
    let mut fields = dx_digest::Fields::new();
    fields.field(rule.rule_class.text()?.as_bytes());
    fields.field(hash(ATTRIBUTE_HASH)?.as_bytes());
    fields.field(hash(IMPLEMENTATION_HASH).unwrap_or_default().as_bytes());
    Some(
        dx_digest::to_hex(&fields.blake3())
            .chars()
            .take(16)
            .collect(),
    )
}

pub(super) fn package_group_digest(group: &Value) -> Option<(String, String)> {
    let name = group.get("name").and_then(Value::as_str)?.to_owned();
    let mut fields = dx_digest::Fields::new();
    for key in ["containedPackage", "includedPackageGroup"] {
        let mut labels = strings_of(group, key);
        labels.sort();
        fields.field(key.as_bytes());
        for label in labels {
            fields.field(label.as_bytes());
        }
    }
    Some((
        name,
        dx_digest::to_hex(&fields.blake3())
            .chars()
            .take(16)
            .collect(),
    ))
}

fn record_of(line: &Line<'_>) -> Option<Record> {
    let rule = line.rule.as_ref()?;
    let name = rule.name.text()?.to_owned();
    let inputs: Vec<Arc<str>> = rule
        .rule_input
        .texts()
        .map(Arc::from)
        .chain(
            rule.rule_class_key
                .text()
                .and_then(|key| key.split_once('%'))
                .map(|(bzl, _)| bzl)
                .filter(|bzl| bzl.starts_with('@'))
                .map(Arc::from),
        )
        .collect();
    let produced = rule.rule_output.texts().map(str::to_owned).collect();
    if name.starts_with('@') {
        return Some(Record {
            aspect_only: Vec::new(),
            name,
            inputs,
            produced,
            reads: Vec::new(),
            generator: None,
            digest: digest_of(rule),
            manual: false,
            opt_in: false,
            release: false,
            kind: None,
            upstream: Vec::new(),
        });
    }
    let tags = tags_of(rule);
    let opt_in = tags.iter().any(|tag| tag == OPT_IN_TAG);
    let manual = has_tag(rule, "manual") || opt_in;
    let kind = rule.rule_class.text().map(|class| Kind {
        class: class.to_owned(),
        size: is_test_kind(class).then(|| {
            rule.attribute("size")
                .and_then(|size| size.string_value.text())
                .unwrap_or("medium")
                .to_owned()
        }),
        suite: class == "test_suite",
        tags: tags.clone(),
    });
    Some(Record {
        aspect_only: if manual && !opt_in {
            aspect_only_inputs(rule)
        } else {
            Vec::new()
        },
        digest: digest_of(rule),
        produced,
        reads: edge_labels(rule, &SOURCE_EDGES),
        upstream: edge_labels(rule, &["upstream"]),
        generator: rule
            .attribute("generator_name")
            .and_then(|generator| generator.string_value.text())
            .map(str::to_owned),
        manual,
        opt_in,
        release: tags.iter().any(|tag| tag == "release"),
        kind,
        name,
        inputs,
    })
}

const COMPACT_HEADER: &[u8] = b"dx-rule-records-v4\n";

const ATTRIBUTE_HASH: &str = "$internal_attr_hash";

const IMPLEMENTATION_HASH: &str = "$rule_implementation_hash";

const HAS_KIND: u8 = 1;
const HAS_SIZE: u8 = 2;
const IS_SUITE: u8 = 4;
const IS_MANUAL: u8 = 8;
const IS_OPT_IN: u8 = 16;
const IS_RELEASE: u8 = 32;
const HAS_GENERATOR: u8 = 64;
const HAS_DIGEST: u8 = 128;

fn lines_of(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

#[derive(Default)]
struct Interner<'a> {
    ids: HashMap<&'a str, u32>,
    order: Vec<&'a str>,
}

impl<'a> Interner<'a> {
    fn id(&mut self, text: &'a str) -> u32 {
        if let Some(id) = self.ids.get(text) {
            return *id;
        }
        let id = u32::try_from(self.order.len()).unwrap_or(u32::MAX);
        let _unused = self.ids.insert(text, id);
        self.order.push(text);
        id
    }

    fn ids_of<T: AsRef<str>>(&mut self, items: &'a [T], out: &mut Vec<u8>) {
        put(out, items.len());
        for item in items {
            let id = self.id(item.as_ref());
            put(out, id as usize);
        }
    }
}

fn put(out: &mut Vec<u8>, value: usize) {
    let mut rest = value;
    while rest >= 0x80 {
        out.push(u8::try_from(rest & 0x7f).unwrap_or(0) | 0x80);
        rest >>= 7;
    }
    out.push(u8::try_from(rest).unwrap_or(0));
}

fn encode_record<'a>(record: &'a Record, strings: &mut Interner<'a>, out: &mut Vec<u8>) {
    let kind = record.kind.as_ref();
    let mut flags = 0u8;
    for (set, bit) in [
        (kind.is_some(), HAS_KIND),
        (kind.is_some_and(|kind| kind.size.is_some()), HAS_SIZE),
        (kind.is_some_and(|kind| kind.suite), IS_SUITE),
        (record.manual, IS_MANUAL),
        (record.opt_in, IS_OPT_IN),
        (record.release, IS_RELEASE),
        (record.generator.is_some(), HAS_GENERATOR),
        (record.digest.is_some(), HAS_DIGEST),
    ] {
        if set {
            flags |= bit;
        }
    }
    out.push(flags);
    put(out, strings.id(&record.name) as usize);
    strings.ids_of(&record.inputs, out);
    strings.ids_of(&record.produced, out);
    strings.ids_of(&record.reads, out);
    strings.ids_of(&record.upstream, out);
    strings.ids_of(&record.aspect_only, out);
    if let Some(generator) = &record.generator {
        put(out, strings.id(generator) as usize);
    }
    if let Some(digest) = &record.digest {
        put(out, strings.id(digest) as usize);
    }
    if let Some(kind) = kind {
        put(out, strings.id(&kind.class) as usize);
        if let Some(size) = &kind.size {
            put(out, strings.id(size) as usize);
        }
        strings.ids_of(&kind.tags, out);
    }
}

pub(crate) fn compact(text: &str) -> Option<Vec<u8>> {
    Some(encode(&json_records(text)?))
}

pub(super) fn json_records(text: &str) -> Option<Vec<Record>> {
    let lines = lines_of(text);
    let parsed = par_map(&lines, |line| {
        let line = serde_json::from_str::<Line<'_>>(line).ok()?;
        Some(record_of(&line))
    });
    let mut records = Vec::with_capacity(parsed.len());
    for entry in parsed {
        records.extend(entry?);
    }
    let nodes: HashSet<String> = records
        .iter()
        .flat_map(|record| core::iter::once(&record.name).chain(&record.produced))
        .cloned()
        .collect();
    for Record { name, inputs, .. } in records
        .iter_mut()
        .filter(|record| record.name.starts_with('@'))
    {
        inputs.retain(|input| links(name, input, |label| nodes.contains(label)));
    }
    Some(records)
}

pub(super) fn encode(records: &[Record]) -> Vec<u8> {
    let mut strings = Interner::default();
    let mut body = Vec::new();
    put(&mut body, records.len());
    for record in records {
        encode_record(record, &mut strings, &mut body);
    }
    let mut out = COMPACT_HEADER.to_vec();
    put(&mut out, strings.order.len());
    for entry in &strings.order {
        put(&mut out, entry.len());
        out.extend_from_slice(entry.as_bytes());
    }
    out.extend_from_slice(&body);
    out
}

pub(super) fn compact_records(bytes: &[u8]) -> Option<Vec<Record>> {
    decode(bytes.strip_prefix(COMPACT_HEADER)?)?
        .into_iter()
        .collect()
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let (first, rest) = self.bytes.split_first()?;
        self.bytes = rest;
        Some(*first)
    }

    fn number(&mut self) -> Option<usize> {
        let mut value = 0usize;
        let mut shift = 0u32;
        loop {
            let byte = self.byte()?;
            value |= usize::from(byte & 0x7f).checked_shl(shift)?;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift = shift.checked_add(7)?;
        }
    }

    fn text(&mut self) -> Option<&'a str> {
        let len = self.number()?;
        let (head, rest) = self.bytes.split_at_checked(len)?;
        self.bytes = rest;
        core::str::from_utf8(head).ok()
    }

    fn shared(&mut self, table: &[Arc<str>]) -> Option<Arc<str>> {
        table.get(self.number()?).cloned()
    }

    fn string(&mut self, table: &[Arc<str>]) -> Option<String> {
        Some(self.shared(table)?.to_string())
    }

    fn list<T>(&mut self, table: &[Arc<str>], item: fn(&Arc<str>) -> T) -> Option<Vec<T>> {
        let count = self.number()?;
        let mut items = Vec::with_capacity(count.min(self.bytes.len()));
        for _ in 0..count {
            items.push(item(table.get(self.number()?)?));
        }
        Some(items)
    }

    fn strings(&mut self, table: &[Arc<str>]) -> Option<Vec<String>> {
        self.list(table, ToString::to_string)
    }

    fn shareds(&mut self, table: &[Arc<str>]) -> Option<Vec<Arc<str>>> {
        self.list(table, Arc::clone)
    }

    fn record(&mut self, table: &[Arc<str>]) -> Option<Record> {
        let flags = self.byte()?;
        let has = |bit: u8| flags & bit != 0;
        let name = self.string(table)?;
        let inputs = self.shareds(table)?;
        let produced = self.strings(table)?;
        let reads = self.strings(table)?;
        let upstream = self.strings(table)?;
        let aspect_only = self.shareds(table)?;
        let generator = if has(HAS_GENERATOR) {
            Some(self.string(table)?)
        } else {
            None
        };
        let digest = if has(HAS_DIGEST) {
            Some(self.string(table)?)
        } else {
            None
        };
        let kind = if has(HAS_KIND) {
            let class = self.string(table)?;
            let size = if has(HAS_SIZE) {
                Some(self.string(table)?)
            } else {
                None
            };
            Some(Kind {
                class,
                size,
                suite: has(IS_SUITE),
                tags: self.strings(table)?,
            })
        } else {
            None
        };
        Some(Record {
            aspect_only,
            digest,
            generator,
            inputs,
            kind,
            manual: has(IS_MANUAL),
            name,
            opt_in: has(IS_OPT_IN),
            produced,
            reads,
            release: has(IS_RELEASE),
            upstream,
        })
    }
}

fn decode(bytes: &[u8]) -> Option<Vec<Option<Record>>> {
    let mut reader = Reader { bytes };
    let count = reader.number()?;
    let mut table = Vec::with_capacity(count.min(reader.bytes.len()));
    for _ in 0..count {
        table.push(Arc::from(reader.text()?));
    }
    let total = reader.number()?;
    let mut records = Vec::with_capacity(total.min(reader.bytes.len()));
    for _ in 0..total {
        records.push(Some(reader.record(&table)?));
    }
    Some(records)
}

fn not_json(detail: String, expression: &'static str) -> ResolveError {
    ResolveError::query(expression, QueryFailure::Output { detail })
}

pub(super) fn parse_records(
    bytes: &[u8],
    expression: &'static str,
) -> Result<Vec<Option<Record>>, ResolveError> {
    if let Some(packed) = bytes.strip_prefix(COMPACT_HEADER) {
        return decode(packed)
            .ok_or_else(|| not_json("cached rule records are corrupt".to_owned(), expression));
    }
    let text = core::str::from_utf8(bytes)
        .map_err(|_utf8| not_json("query output is not UTF-8".to_owned(), expression))?;
    let lines = lines_of(text);
    let parsed = par_map(&lines, |line| {
        serde_json::from_str::<Line<'_>>(line).map(|line| record_of(&line))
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

/// One `streamed_jsonproto` line, decoded straight into the rule fields a
/// record keeps: strings borrow from the line unless they hold escapes,
/// and every other field and attribute value is skipped, never built into
/// a JSON tree. The shapes are Bazel's Build proto; a string or string
/// list of another type reads as absent, as it did through `Value`.
#[derive(Deserialize)]
struct Line<'a> {
    #[serde(borrow, default)]
    rule: Option<Rule<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule<'a> {
    #[serde(borrow, default)]
    attribute: Option<Vec<Attribute<'a>>>,
    #[serde(borrow, default)]
    name: Loose<'a>,
    #[serde(borrow, default)]
    rule_class: Loose<'a>,
    #[serde(borrow, default)]
    rule_class_key: Loose<'a>,
    #[serde(borrow, default)]
    rule_input: Loose<'a>,
    #[serde(borrow, default)]
    rule_output: Loose<'a>,
}

impl<'a> Rule<'a> {
    fn attributes(&self) -> impl Iterator<Item = &Attribute<'a>> {
        self.attribute.iter().flatten()
    }

    /// The first attribute called `wanted`.
    fn attribute(&self, wanted: &str) -> Option<&Attribute<'a>> {
        self.attributes()
            .find(|attribute| attribute.name.text() == Some(wanted))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attribute<'a> {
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

/// The `stringValue` and then each `stringListValue` item, the order the
/// edge and aspect labels were always read in.
fn values<'v>(string_value: &'v Loose<'_>, list: &'v Loose<'_>) -> impl Iterator<Item = &'v str> {
    string_value.text().into_iter().chain(list.texts())
}

/// A JSON value kept only as far as a string or a list of strings: other
/// values, and the non-string items of a list, are skipped unread.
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

    fn visit_borrowed_str<E: de::Error>(self, value: &'de str) -> Result<Self::Value, E> {
        Ok(Loose::Text(Cow::Borrowed(value)))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(Loose::Text(Cow::Owned(value.to_owned())))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(Loose::Text(Cow::Owned(value)))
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

fn edge_labels(rule: &Rule<'_>, edges: &[&str]) -> Vec<String> {
    rule.attributes()
        .filter(|attribute| attribute.name.text().is_some_and(|name| edges.contains(&name)))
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
    let named = attribute
        .name
        .text()
        .is_some_and(|name| !SOURCE_EDGES.contains(&name));
    typed && named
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
    let inputs: Vec<&str> = rule.rule_input.texts().collect();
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
