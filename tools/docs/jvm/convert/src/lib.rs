extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use std::path::Path;

use documentation_ir::escape_segment;
use documentation_ir::json::{JsonError, array, field, string, strings};
use documentation_ir::proto::{
    DocIr, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::sorted_shard;
use documentation_ir::tool::{
    self, FlagError, PathIoError, SourcesError, WriteShardError, path_io,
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

#[derive(Debug, thiserror::Error)]
enum JvmConvertError {
    #[error("cannot decode dep shard {path}: {error}")]
    BadDepShard {
        path: String,
        error: documentation_ir::Error,
    },
    #[error("{at} 'receiver' is not a non-empty string")]
    BadReceiver { at: String },
    #[error("duplicate id {id}: '{first}' and '{second}'")]
    DuplicateId {
        first: String,
        id: String,
        second: String,
    },
    #[error(transparent)]
    Flag(#[from] FlagError),
    #[error("dep shard language '{language}' is not a JVM language")]
    ForeignDepShard { language: String },
    #[error("JVM doc JSON language '{found}' does not match '{language}'")]
    ForeignLanguage { found: String, language: String },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("{at} has an invalid name '{qualified}'")]
    InvalidName { at: String, qualified: String },
    #[error("invalid package '{package}'")]
    InvalidPackage { package: String },
    #[error(transparent)]
    Json(#[from] JsonError),
    #[error("{at} has kind '{kind}', not valid for {language}")]
    KindNotForLanguage {
        at: String,
        kind: String,
        language: String,
    },
    #[error("JVM doc JSON is malformed: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("{at} 'member_of' is not a string")]
    MemberOfNotString { at: String },
    #[error("{at} '{qualified}' has no positive line")]
    NoPositiveLine { at: String, qualified: String },
    #[error("JVM doc JSON lists no public symbols")]
    NoSymbols,
    #[error("{at} is not an object")]
    NotObject { at: String },
    #[error("{at} '{qualified}' has an overload list that does not match its kind")]
    OverloadMismatch { at: String, qualified: String },
    #[error("{at} 'params' holds a non-object")]
    ParamNotObject { at: String },
    #[error(transparent)]
    Read(PathIoError),
    #[error("{at} '{qualified}' has a receiver, valid only for a kotlin property")]
    ReceiverNotAllowed { at: String, qualified: String },
    #[error("{at} '{qualified}' must end in '$' exactly when it is a scala object")]
    ScalaObjectName { at: String, qualified: String },
    #[error(transparent)]
    Sources(SourcesError),
    #[error("{at} has unknown kind '{kind}'")]
    UnknownKind { at: String, kind: String },
    #[error("{at} '{qualified}' names {file}, not in the srcs manifest")]
    UnlistedSource {
        at: String,
        file: String,
        qualified: String,
    },
    #[error("JVM doc JSON format {found:?} is not supported, expected {FORMAT}")]
    UnsupportedFormat { found: Option<u64> },
    #[error("--language '{language}' is not supported")]
    UnsupportedLanguage { language: String },
    #[error(transparent)]
    Write(WriteShardError),
}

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

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("jvm_convert", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: jvm_convert --json FILE --language java|kotlin|scala --package NAME \
     --srcs-manifest FILE [--dep-shard FILE]... --out FILE"
}

fn parse(args: &[String]) -> Result<Options, JvmConvertError> {
    let mut flags = tool::flags(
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
        return Err(JvmConvertError::UnsupportedLanguage {
            language: options.language,
        });
    }
    Ok(options)
}

fn run(options: &Options) -> Result<(), JvmConvertError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(JvmConvertError::Read)?;
    let manifest = path_io::read_to_string(Path::new(&options.srcs_manifest))
        .map_err(JvmConvertError::Read)?;
    let mut deps = Vec::new();
    for path in &options.dep_shards {
        let bytes = path_io::read(Path::new(path)).map_err(JvmConvertError::Read)?;
        let shard = documentation_ir::decode_shard(&bytes).map_err(|error| {
            JvmConvertError::BadDepShard {
                path: path.clone(),
                error,
            }
        })?;
        deps.push(shard);
    }
    let shard = convert(&json, &options.language, &options.package, &manifest, &deps)?;
    tool::write_shard(&options.out, &shard).map_err(JvmConvertError::Write)
}

fn optional<'obj>(object: &'obj Map<String, Value>, key: &str) -> Option<&'obj Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn kind_of(name: &str, language: &str, at: &str) -> Result<Kind, JvmConvertError> {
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
        other => {
            return Err(JvmConvertError::UnknownKind {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    };
    let allowed = match language {
        "java" => JAVA_KINDS,
        "kotlin" => KOTLIN_KINDS,
        _ => SCALA_KINDS,
    };
    if !allowed.contains(&name) {
        return Err(JvmConvertError::KindNotForLanguage {
            at: at.to_owned(),
            kind: name.to_owned(),
            language: language.to_owned(),
        });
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

fn parse_manifest(text: &str) -> Result<Manifest, SourcesError> {
    Ok(Manifest(
        tool::parse_sources(text)?
            .into_iter()
            .map(|source| {
                (
                    source.exec_path.replace('\\', "/"),
                    (source.rel.replace('\\', "/"), source.generated),
                )
            })
            .collect(),
    ))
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

fn params_of(item: &Map<String, Value>, at: &str) -> Result<Vec<Param>, JvmConvertError> {
    let mut params = Vec::new();
    if optional(item, "params").is_some() {
        for param in array(item, "params", at)? {
            let entry = param
                .as_object()
                .ok_or_else(|| JvmConvertError::ParamNotObject { at: at.to_owned() })?;
            params.push(Param {
                name: string(entry, "name", at)?,
                r#type: string(entry, "type", at)?,
                doc: string(entry, "doc", at)?,
            });
        }
    }
    Ok(params)
}

fn returns_of(item: &Map<String, Value>, at: &str) -> Result<Option<Returns>, JvmConvertError> {
    Ok(match optional(item, "returns") {
        Some(value) => {
            let object = value
                .as_object()
                .ok_or_else(|| JvmConvertError::NotObject {
                    at: format!("{at} 'returns'"),
                })?;
            Some(Returns {
                r#type: string(object, "type", at)?,
                doc: string(object, "doc", at)?,
            })
        }
        None => None,
    })
}

fn receiver_of(item: &Map<String, Value>, at: &str) -> Result<Option<String>, JvmConvertError> {
    Ok(match optional(item, "receiver") {
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or_else(|| JvmConvertError::BadReceiver { at: at.to_owned() })?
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
) -> Result<Record, JvmConvertError> {
    let at = format!("JVM doc JSON symbol {index}");
    let item = raw
        .as_object()
        .ok_or_else(|| JvmConvertError::NotObject { at: at.clone() })?;
    let qualified = string(item, "qualified", &at)?;
    if qualified.is_empty() || qualified.split('.').any(str::is_empty) {
        return Err(JvmConvertError::InvalidName { at, qualified });
    }
    let kind_name = string(item, "kind", &at)?;
    let kind = kind_of(&kind_name, language, &at)?;
    let overload = optional(item, "overload")
        .map(|_| strings(item, "overload", &at))
        .transpose()?;
    if kind.callable != overload.is_some() {
        return Err(JvmConvertError::OverloadMismatch { at, qualified });
    }
    let receiver = receiver_of(item, &at)?;
    if receiver.is_some() && !(language == "kotlin" && kind.kind == SymbolKind::Property) {
        return Err(JvmConvertError::ReceiverNotAllowed { at, qualified });
    }
    if language == "scala" {
        let is_object = kind_name == "object";
        let last = qualified.rsplit('.').next().unwrap_or_default();
        if is_object != last.ends_with('$') {
            return Err(JvmConvertError::ScalaObjectName { at, qualified });
        }
    }
    let file = string(item, "file", &at)?.replace('\\', "/");
    let Some(&(ref rel, generated)) = manifest.0.get(&file) else {
        return Err(JvmConvertError::UnlistedSource {
            at,
            file,
            qualified,
        });
    };
    let Some(line) = field(item, "line", &at)?.as_u64().filter(|line| *line > 0) else {
        return Err(JvmConvertError::NoPositiveLine { at, qualified });
    };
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
                .ok_or_else(|| JvmConvertError::MemberOfNotString { at: at.clone() })?
                .to_owned(),
        ),
        None => None,
    };
    let implements = optional(item, "implements")
        .map(|_| strings(item, "implements", &at))
        .transpose()?
        .unwrap_or_default();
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
) -> Result<DocIr, JvmConvertError> {
    let parsed: Value = serde_json::from_str(json).map_err(JvmConvertError::Malformed)?;
    let at = "JVM doc JSON";
    let root = parsed
        .as_object()
        .ok_or_else(|| JvmConvertError::NotObject { at: at.to_owned() })?;
    match field(root, "format", at)?.as_u64() {
        Some(FORMAT) => {}
        other => return Err(JvmConvertError::UnsupportedFormat { found: other }),
    }
    let found = string(root, "language", at)?;
    if found != language {
        return Err(JvmConvertError::ForeignLanguage {
            found,
            language: language.to_owned(),
        });
    }
    drop(string(root, "tool", at)?);
    drop(string(root, "tool_version", at)?);
    if package.is_empty() || package.contains(':') {
        return Err(JvmConvertError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let manifest = parse_manifest(srcs_manifest).map_err(JvmConvertError::Sources)?;
    let items = array(root, "symbols", at)?;
    if items.is_empty() {
        return Err(JvmConvertError::NoSymbols);
    }
    let prefix = format!("{language}:{package}:");
    let mut records = Vec::new();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let record = record(item, index, &prefix, language, &manifest)?;
        if let Some(first) = seen.insert(record.id.clone(), record.key.clone()) {
            return Err(JvmConvertError::DuplicateId {
                first,
                id: record.id,
                second: record.key,
            });
        }
        records.push(record);
    }
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    for dep in deps {
        if !LANGUAGES.contains(&dep.language.as_str()) {
            return Err(JvmConvertError::ForeignDepShard {
                language: dep.language.clone(),
            });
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
    sorted_shard(language, package, symbols).map_err(JvmConvertError::InvalidIr)
}

#[cfg(test)]
mod lib_tests;
