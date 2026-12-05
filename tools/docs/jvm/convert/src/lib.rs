//! JVM documentation JSON converter.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::fs;

use documentation_ir::escape_segment;
use documentation_ir::json::{field, string};
use documentation_ir::proto::{
    DocIr, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use serde_json::{Map, Value};

const FORMAT: u64 = 1;
const JAVA_KINDS: &[&str] = &[
    "constructor",
    "method",
    "field",
    "constant",
    "class",
    "record",
    "interface",
    "annotation",
    "enum",
    "enum_constant",
    "package",
];
const KOTLIN_KINDS: &[&str] = &[
    "constructor",
    "function",
    "property",
    "class",
    "object",
    "interface",
    "annotation",
    "enum",
    "enum_constant",
    "typealias",
    "package",
];
const SCALA_KINDS: &[&str] = &[
    "constructor",
    "function",
    "property",
    "class",
    "object",
    "trait",
    "typealias",
    "enum",
    "enum_constant",
    "package",
];
const LANGUAGES: [&str; 3] = ["java", "kotlin", "scala"];

struct Kind {
    callable: bool,
    kind: SymbolKind,
}

struct Manifest(BTreeMap<String, (String, bool)>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    dep_shards: Vec<String>,
    json: String,
    language: String,
    out: String,
    package: String,
    srcs_manifest: String,
}

struct Record {
    doc: String,
    id: String,
    implements: Vec<String>,
    key: String,
    member_of: Option<String>,
    symbol: Symbol,
}

struct Resolver {
    keys: BTreeMap<String, String>,
}

impl Resolver {
    fn resolve(&self, target: &str) -> Option<&String> {
        self.keys.get(target.trim())
    }

    fn rewrite(&self, doc: &str) -> String {
        let mut out = String::with_capacity(doc.len());
        let mut opens: Vec<usize> = Vec::new();
        let mut rest = doc;
        while let Some(ch) = rest.chars().next() {
            match ch {
                '[' => opens.push(out.len()),
                ']' => {
                    let popped = opens.pop();
                    if let (Some(open), Some(after)) = (
                        popped,
                        rest.strip_prefix(']')
                            .and_then(|tail| tail.strip_prefix("(jvm:")),
                    ) && let Some(end) = target_end(after)
                        && let Some(target) = after.get(..end)
                        && let Some(label) = out
                            .get(open.saturating_add(1)..)
                            .map(|text| text.replace('`', ""))
                        && let Some(next) = after.get(end.saturating_add(1)..)
                    {
                        out.truncate(open);
                        match self.resolve(target) {
                            Some(id) => write!(out, "[{label}](dx:{id})").unwrap_or_default(),
                            None => write!(out, "`{label}`").unwrap_or_default(),
                        }
                        rest = next;
                        continue;
                    }
                }
                _ => {}
            }
            out.push(ch);
            rest = rest.get(ch.len_utf8()..).unwrap_or_default();
        }
        out
    }
}

/// Runs the converter with command line arguments.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("jvm_convert", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: jvm_convert --json FILE --language java|kotlin|scala --package NAME \
     --srcs-manifest FILE [--dep-shard FILE]... --out FILE"
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut flags = documentation_ir::tool::flags(
        args,
        &[
            "--json",
            "--language",
            "--package",
            "--srcs-manifest",
            "--dep-shard",
            "--out",
        ],
    )?;
    let json = flags.one("--json")?;
    let language = flags.one("--language")?;
    let package = flags.one("--package")?;
    let srcs_manifest = flags.one("--srcs-manifest")?;
    let dep_shards = flags.many("--dep-shard");
    let out = flags.one("--out")?;
    let options = Options {
        dep_shards,
        json,
        language,
        out,
        package,
        srcs_manifest,
    };
    if !LANGUAGES.contains(&options.language.as_str()) {
        return Err(format!(
            "--language '{}' is not supported",
            options.language
        ));
    }
    Ok(options)
}

fn run(options: &Options) -> Result<(), String> {
    let read = |path: &str| fs::read(path).map_err(|error| format!("cannot read {path}: {error}"));
    let json = String::from_utf8(read(&options.json)?)
        .map_err(|error| format!("{} is not UTF-8: {error}", options.json))?;
    let manifest = String::from_utf8(read(&options.srcs_manifest)?)
        .map_err(|error| format!("{} is not UTF-8: {error}", options.srcs_manifest))?;
    let mut deps = Vec::new();
    for path in &options.dep_shards {
        let shard = documentation_ir::decode_shard(&read(path)?)
            .map_err(|error| format!("cannot decode dep shard {path}: {error:?}"))?;
        deps.push(shard);
    }
    let shard = convert(&json, &options.language, &options.package, &manifest, &deps)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(String::from)
}

fn optional<'obj>(object: &'obj Map<String, Value>, key: &str) -> Option<&'obj Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn strings(value: &Value, what: &str, at: &str) -> Result<Vec<String>, String> {
    value
        .as_array()
        .ok_or_else(|| format!("{at} '{what}' is not a list"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{at} '{what}' holds a non-string"))
        })
        .collect()
}

fn kind_of(name: &str, language: &str, at: &str) -> Result<Kind, String> {
    let (kind, callable) = match name {
        "constructor" | "method" => (SymbolKind::Method, true),
        "function" => (SymbolKind::Function, true),
        "field" => (SymbolKind::Field, false),
        "property" => (SymbolKind::Property, false),
        "constant" => (SymbolKind::Constant, false),
        "class" | "record" | "object" => (SymbolKind::Class, false),
        "interface" | "annotation" | "trait" => (SymbolKind::Interface, false),
        "enum" => (SymbolKind::Enum, false),
        "enum_constant" => (SymbolKind::EnumVariant, false),
        "typealias" => (SymbolKind::TypeAlias, false),
        "package" => (SymbolKind::Module, false),
        other => return Err(format!("{at} has unknown kind '{other}'")),
    };
    let allowed = match language {
        "java" => JAVA_KINDS,
        "kotlin" => KOTLIN_KINDS,
        _ => SCALA_KINDS,
    };
    if !allowed.contains(&name) {
        return Err(format!("{at} has kind '{name}', not valid for {language}"));
    }
    Ok(Kind { callable, kind })
}

fn key_of(qualified: &str, overload: Option<&[String]>, receiver: Option<&str>) -> String {
    match (overload, receiver) {
        (Some(types), _) => format!("{qualified}({})", types.join(",")),
        (None, Some(receiver)) => format!("{qualified}@{receiver}"),
        (None, None) => qualified.to_owned(),
    }
}

fn id_of(
    prefix: &str,
    qualified: &str,
    overload: Option<&[String]>,
    receiver: Option<&str>,
) -> String {
    let mut segments: Vec<&str> = qualified.split('.').collect();
    let last = segments.pop().unwrap_or_default();
    let mut id = String::from(prefix);
    for segment in segments {
        id.push_str(&escape_segment(segment));
        id.push('.');
    }
    id.push_str(&escape_segment(&key_of(last, overload, receiver)));
    id
}

fn unescape(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'~' {
            let hex = text.get(index.saturating_add(1)..index.saturating_add(3))?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index = index.saturating_add(3);
        } else {
            out.push(byte);
            index = index.saturating_add(1);
        }
    }
    String::from_utf8(out).ok()
}

fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let mut map = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        let &[exec, rel, generated] = parts.as_slice() else {
            return Err(format!(
                "srcs manifest line {} is malformed",
                index.saturating_add(1)
            ));
        };
        drop(map.insert(
            exec.replace('\\', "/"),
            (rel.replace('\\', "/"), generated == "1"),
        ));
    }
    Ok(Manifest(map))
}

fn target_end(after: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (index, ch) in after.char_indices() {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' if depth == 0 => return Some(index),
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

fn params_of(item: &Map<String, Value>, at: &str) -> Result<Vec<Param>, String> {
    let mut params = Vec::new();
    if let Some(list) = optional(item, "params") {
        for param in list
            .as_array()
            .ok_or_else(|| format!("{at} 'params' is not a list"))?
        {
            let entry = param
                .as_object()
                .ok_or_else(|| format!("{at} 'params' holds a non-object"))?;
            params.push(Param {
                name: string(entry, "name", at)?,
                r#type: string(entry, "type", at)?,
                doc: string(entry, "doc", at)?,
            });
        }
    }
    Ok(params)
}

fn returns_of(item: &Map<String, Value>, at: &str) -> Result<Option<Returns>, String> {
    Ok(match optional(item, "returns") {
        Some(value) => {
            let object = value
                .as_object()
                .ok_or_else(|| format!("{at} 'returns' is not an object"))?;
            Some(Returns {
                r#type: string(object, "type", at)?,
                doc: string(object, "doc", at)?,
            })
        }
        None => None,
    })
}

fn receiver_of(item: &Map<String, Value>, at: &str) -> Result<Option<String>, String> {
    Ok(match optional(item, "receiver") {
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or_else(|| format!("{at} 'receiver' is not a non-empty string"))?
                .to_owned(),
        ),
        None => None,
    })
}

fn record(
    raw: &Value,
    index: usize,
    prefix: &str,
    language: &str,
    manifest: &Manifest,
) -> Result<Record, String> {
    let at = format!("JVM doc JSON symbol {index}");
    let item = raw
        .as_object()
        .ok_or_else(|| format!("{at} is not an object"))?;
    let qualified = string(item, "qualified", &at)?;
    if qualified.is_empty() || qualified.split('.').any(str::is_empty) {
        return Err(format!("{at} has an invalid name '{qualified}'"));
    }
    let kind = kind_of(&string(item, "kind", &at)?, language, &at)?;
    let overload = match optional(item, "overload") {
        Some(value) => Some(strings(value, "overload", &at)?),
        None => None,
    };
    if kind.callable != overload.is_some() {
        return Err(format!(
            "{at} '{qualified}' has an overload list that does not match its kind"
        ));
    }
    let receiver = receiver_of(item, &at)?;
    if receiver.is_some() && !(language == "kotlin" && kind.kind == SymbolKind::Property) {
        return Err(format!(
            "{at} '{qualified}' has a receiver, valid only for a kotlin property"
        ));
    }
    if language == "scala" {
        let is_object = string(item, "kind", &at)? == "object";
        let last = qualified.rsplit('.').next().unwrap_or_default();
        if is_object != last.ends_with('$') {
            return Err(format!(
                "{at} '{qualified}' must end in '$' exactly when it is a scala object"
            ));
        }
    }
    let file = string(item, "file", &at)?.replace('\\', "/");
    let Some(&(ref rel, generated)) = manifest.0.get(&file) else {
        return Err(format!(
            "{at} '{qualified}' names {file}, not in the srcs manifest"
        ));
    };
    let line = field(item, "line", &at)?
        .as_u64()
        .filter(|line| *line > 0)
        .ok_or_else(|| format!("{at} '{qualified}' has no positive line"))?;
    let types = overload.as_deref();
    let key = key_of(&qualified, types, receiver.as_deref());
    let id = id_of(prefix, &qualified, types, receiver.as_deref());
    let display_name = format!(
        "{qualified}{}",
        types.map_or_else(String::new, |list| format!("({})", list.join(", ")))
    );
    let params = params_of(item, &at)?;
    let returns = returns_of(item, &at)?;
    let member_of = match optional(item, "member_of") {
        Some(value) => Some(
            value
                .as_str()
                .ok_or_else(|| format!("{at} 'member_of' is not a string"))?
                .to_owned(),
        ),
        None => None,
    };
    let implements = match optional(item, "implements") {
        Some(value) => strings(value, "implements", &at)?,
        None => Vec::new(),
    };
    let signature_text = string(item, "signature", &at)?;
    let doc = string(item, "doc", &at)?;
    let symbol = Symbol {
        id: id.clone(),
        kind: i32::from(kind.kind),
        signature_text,
        params,
        returns,
        source: Some(SourceRef {
            file: rel.clone(),
            line,
            generated,
        }),
        visibility: i32::from(Visibility::Public),
        display_name,
        ..Symbol::default()
    };
    Ok(Record {
        doc,
        id,
        implements,
        key,
        member_of,
        symbol,
    })
}

fn convert(
    json: &str,
    language: &str,
    package: &str,
    srcs_manifest: &str,
    deps: &[DocIr],
) -> Result<DocIr, String> {
    let parsed: Value = serde_json::from_str(json)
        .map_err(|error| format!("JVM doc JSON is malformed: {error}"))?;
    let root = parsed.as_object().ok_or("JVM doc JSON is not an object")?;
    let at = "JVM doc JSON";
    match field(root, "format", at)?.as_u64() {
        Some(FORMAT) => {}
        other => {
            return Err(format!(
                "JVM doc JSON format {other:?} is not supported, expected {FORMAT}"
            ));
        }
    }
    let found = string(root, "language", at)?;
    if found != language {
        return Err(format!(
            "JVM doc JSON language '{found}' does not match '{language}'"
        ));
    }
    drop(string(root, "tool", at)?);
    drop(string(root, "tool_version", at)?);
    if package.is_empty() || package.contains(':') {
        return Err(format!("invalid package '{package}'"));
    }
    let manifest = parse_manifest(srcs_manifest)?;
    let items = field(root, "symbols", at)?
        .as_array()
        .ok_or("JVM doc JSON 'symbols' is not a list")?;
    if items.is_empty() {
        return Err("JVM doc JSON lists no public symbols".to_owned());
    }
    let prefix = format!("{language}:{package}:");
    let mut records = Vec::new();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let record = record(item, index, &prefix, language, &manifest)?;
        if let Some(first) = seen.insert(record.id.clone(), record.key.clone()) {
            return Err(format!(
                "duplicate id {}: '{first}' and '{}'",
                record.id, record.key
            ));
        }
        records.push(record);
    }
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    for dep in deps {
        if !LANGUAGES.contains(&dep.language.as_str()) {
            return Err(format!(
                "dep shard language '{}' is not a JVM language",
                dep.language
            ));
        }
        let dep_prefix = format!("{}:{}:", dep.language, dep.package);
        for symbol in &dep.symbols {
            if let Some(key) = symbol.id.strip_prefix(&dep_prefix).and_then(unescape) {
                drop(keys.insert(key, symbol.id.clone()));
            }
        }
    }
    for record in &records {
        drop(keys.insert(record.key.clone(), record.id.clone()));
    }
    let resolver = Resolver { keys };
    let mut symbols = Vec::new();
    for mut record in records {
        let member_of: Vec<String> = record
            .member_of
            .iter()
            .filter_map(|target| resolver.resolve(target).cloned())
            .collect();
        let implements: BTreeSet<String> = record
            .implements
            .iter()
            .filter_map(|target| resolver.resolve(target).cloned())
            .collect();
        if !member_of.is_empty() || !implements.is_empty() {
            record.symbol.relations = Some(Relations {
                member_of,
                implements: implements.into_iter().collect(),
                ..Relations::default()
            });
        }
        record.symbol.doc_markdown = resolver.rewrite(&record.doc);
        symbols.push(record.symbol);
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: language.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(|error| format!("invalid IR: {error:?}"))?;
    Ok(shard)
}

#[cfg(test)]
mod lib_tests;
