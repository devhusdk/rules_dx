//! Dart docs extractor.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

/// Doc.
pub mod doc;

#[cfg(test)]
mod lib_tests;

use alloc::collections::BTreeMap;
use alloc::fmt;
use std::path::Path;

use documentation_ir::json::{self, JsonError};
use documentation_ir::proto::{DocIr, Extension, Relations, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::Value;
use documentation_ir::tool;
use std::error::Error;

const LANGUAGE: &str = "dart";
const KEY_CONFIG: &str = "dart.config";
const KEY_INCOMPLETE: &str = "dart.incomplete";
const CONFIG: &str = "dartdoc=index.json";

const OBJECT_MEMBERS: [&str; 5] = [
    "hashCode",
    "noSuchMethod",
    "operator ==",
    "runtimeType",
    "toString",
];
/// Item.

/// Item.
/// Dart extract error.
#[derive(Debug)]
pub enum DartExtractError {
    InvalidIr(documentation_ir::Error),
    /// Invalid package.
    InvalidPackage { package: String },
    /// Io.
    Io(PathIoError),
    /// Json.
    Json(JsonError),
    /// Malformed index.
    MalformedIndex(serde_json::Error),
    /// No public api.
    NoPublicApi { package: String },
    /// Not alist.
    NotAList,
    /// Not an object.
    NotAnObject { at: String },
    /// Unknown parent.
    UnknownParent { href: String  name: String,},
    Write(WriteShardError),
}
#[inline]

impl fmt::Display for DartExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Io(ref error) => error.fmt(f),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::MalformedIndex(ref error) => write!(f, "dartdoc index is malformed: {error}"),
            Self::NotAList => f.write_str("dartdoc index is not a list"),
            Self::NotAnObject { ref at } => write!(f, "{at} is not an object"),
            Self::Json(ref error) => error.fmt(f),
            Self::UnknownParent { ref name, ref href } => {
                write!(f, "'{name}' is enclosed by unknown '{href}'")
            }
            Self::NoPublicApi { ref package } => write!(
                f,
                "dartdoc index lists no public Dart API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}
#[inline]

impl Error for DartExtractError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::MalformedIndex(ref error) => Some(error),
            Self::Json(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::InvalidPackage { package: _}
            | Self::NotAList
            | Self::NotAnObject { at: _}
            | Self::UnknownParent { name: _, href: _}
            | Self::NoPublicApi { package: _}
            | Self::InvalidIr(_) => None,
        }
    }

    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }
}
/// Item.

/// Item.
/// The options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The index.
    pub index: String,
    pub out: String,
    pub package: String,
}

struct Entry {
    desc: String,
    href: String,
    kind: u64,
    name: String,
    parent: Option<String>,
}
/// Item.
#[inline]

#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("dart_extract", usage(), parse, run, args)
}
/// Item.
#[inline]

#[must_use]
pub fn usage() -> &'static str {
    "usage: dart_extract --index FILE --package NAME --out FILE"
/// Item.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
}

pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--index", "--package", "--out"])?;
    Ok(Options {
        index: flags.one("--index")?,
        package: flags.one("--package")?,
        out: flags.one("--out")?,
    })
/// Item.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
}

pub fn run(options: &Options) -> Result<(), DartExtractError> {
    let json = path_io::read_to_string(Path::new(&options.index)).map_err(DartExtractError::Io)?;
    let shard = convert(&json, &options.package)?;
    tool::write_shard(&options.out, &shard).map_err(DartExtractError::Write)
}

fn entry(value: &Value, at: &str) -> Result<Entry, DartExtractError> {
    let object = value
        .as_object()
        .ok_or_else(|| DartExtractError::NotAnObject { at: at.to_owned() })?;
    let parent = match object.get("enclosedBy") {
        None | Some(Value::Null) => None,
        Some(Value::Object(parent)) => Some(
            json::string(parent, "href", &format!("{at} enclosedBy"))
                .map_err(DartExtractError::Json)?,
        ),
        Some(_) => {
            return Err(DartExtractError::NotAnObject {
                at: format!("{at} 'enclosedBy'"),
            });
        }
    };
    let text = |key: &str| json::string(object, key, at).map_err(DartExtractError::Json);
    Ok(Entry {
        name: text("name")?,
        kind: json::number(object, "kind", at).map_err(DartExtractError::Json)?,
        href: text("href")?,
        desc: text("desc").unwrap_or_default(),
        parent,
    })
}

fn kind_of(kind: u64, parent_kind: Option<u64>) -> Option<(SymbolKind, &'static str)> {
    Some(match kind {
        9 => (SymbolKind::Module, "library"),
        3 => (SymbolKind::Class, "class"),
        11 => (SymbolKind::Interface, "mixin"),
        5 => (SymbolKind::Enum, "enum"),
        6 => (SymbolKind::Class, "extension"),
        7 => (SymbolKind::Class, "extension type"),
        21 => (SymbolKind::TypeAlias, "typedef"),
        8 => (SymbolKind::Function, "function"),
        10 => (SymbolKind::Method, "method"),
        2 => (SymbolKind::Method, "constructor"),
        0 | 16 => (SymbolKind::Property, "property"),
        20 => (SymbolKind::Variable, "variable"),
        1 if parent_kind == Some(5) => (SymbolKind::EnumVariant, "enum value"),
        19 | 1 => (SymbolKind::Constant, "const"),
        _ => return None,
    })
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
/// Item.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
}

pub fn convert(json: &str, package: &str) -> Result<DocIr, DartExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(DartExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let root: Value = serde_json::from_str(json).map_err(DartExtractError::MalformedIndex)?;
    let list = root.as_array().ok_or(DartExtractError::NotAList)?;
    let entries: Vec<Entry> = list
        .iter()
        .enumerate()
        .map(|(index, value)| entry(value, &format!("dartdoc index entry {index}")))
        .collect::<Result<_, _>>()?;
    let by_href: BTreeMap<&str, &Entry> = entries.iter().map(|e| (e.href.as_str(), e)).collect();

    let prefix = format!("{LANGUAGE}:{package}:");
    let mut ids: BTreeMap<&str, String> = BTreeMap::new();
    let mut symbols = Vec::new();
    for entry in &entries {
        let parent = match &entry.parent {
            Some(href) => Some(*by_href.get(href.as_str()).ok_or_else(|| {
                DartExtractError::UnknownParent {
                    name: entry.name.clone(),
                    href: href.clone(),
                }
            })?),
            None => None,
        };
        let Some((kind, keyword)) = kind_of(entry.kind, parent.map(|p| p.kind)) else {
            continue;
        };
        if parent.is_some_and(|p| p.kind == 11) && OBJECT_MEMBERS.contains(&entry.name.as_str()) {
            continue;
        }
        let segment = documentation_ir::escape_segment(&entry.name);
        let qualified = match parent.and_then(|p| ids.get(p.href.as_str())) {
            Some(parent_id) => format!("{parent_id}.{segment}"),
            None if parent.is_some() => continue,
            None => segment,
        };
        ids.insert(entry.href.as_str(), qualified.clone());
        let member_of = parent
            .and_then(|p| ids.get(p.href.as_str()))
            .map(|id| format!("{prefix}{id}"))
            .into_iter()
            .collect::<Vec<_>>();
        let mut extensions = vec![extension(KEY_CONFIG, CONFIG)];
        if entry.desc.is_empty() {
            extensions.push(extension(KEY_INCOMPLETE, "doc"));
        }
        symbols.push(Symbol {
            id: format!("{prefix}{qualified}"),
            kind: kind as i32,
            signature_text: format!("{keyword} {}", entry.name),
            doc_markdown: entry.desc.trim().to_owned(),
            visibility: Visibility::Public as i32,
            relations: if member_of.is_empty() {
                None
            } else {
                Some(Relations {
                    member_of,
                    implements: Vec::new(),
                    reexported_as: Vec::new(),
                })
            },
            extensions,
            display_name: entry.name.clone(),
            ..Symbol::default()
        });
    }
    if symbols.is_empty() {
        return Err(DartExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|a, b| a.id.cmp(&b.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(DartExtractError::InvalidIr)?;
    Ok(shard)
}
