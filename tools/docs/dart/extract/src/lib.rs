//! Converts the dart doc index into the documentation IR.
extern crate alloc;

/// Staging and running of dart doc.
pub mod doc;

#[cfg(test)]
mod lib_tests;
use alloc::collections::BTreeMap;
use core::fmt;

use documentation_ir::json::{self, JsonError};
use documentation_ir::proto::{DocIr, Extension, Relations, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

use serde_json::Value;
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

/// A failure converting a dart doc index.
#[derive(Debug)]
pub enum DartExtractError {
    /// The converted IR is invalid.
    InvalidIr(documentation_ir::Error),
    /// The package name is invalid.
    InvalidPackage {
        /// Name of the package.
        package: String,
    },
    /// A file operation failed.
    Io(PathIoError),
    /// The JSON could not be read or written.
    Json(JsonError),
    /// The index is malformed.
    MalformedIndex(serde_json::Error),
    /// The package has no public API.
    NoPublicApi {
        /// Name of the package.
        package: String,
    },
    /// A value should be a list but is not.
    NotAList,
    /// A value should be an object but is not.
    NotAnObject {
        /// Location of the value.
        at: String,
    },
    /// An entry names a parent that is not in the index.
    UnknownParent {
        /// Link of the entry.
        href: String,
        /// Name of the entry.
        name: String,
    },
    /// The shard could not be written.
    Write(WriteShardError),
}

impl fmt::Display for DartExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Io(ref error) => error.fmt(f),
            Self::Json(ref error) => error.fmt(f),
            Self::MalformedIndex(ref error) => write!(f, "dartdoc index is malformed: {error}"),
            Self::NoPublicApi { ref package } => write!(
                f,
                "dartdoc index lists no public Dart API of package '{package}'"
            ),
            Self::NotAList => f.write_str("dartdoc index is not a list"),
            Self::NotAnObject { ref at } => write!(f, "{at} is not an object"),
            Self::UnknownParent { ref name, ref href } => {
                write!(f, "'{name}' is enclosed by unknown '{href}'")
            }
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl core::error::Error for DartExtractError {
    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::MalformedIndex(ref error) => Some(error),
            Self::Json(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::InvalidPackage { .. }
            | Self::NotAList
            | Self::NotAnObject { .. }
            | Self::UnknownParent { .. }
            | Self::NoPublicApi { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

/// Options of one extraction run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// File that holds the dart doc index.
    pub index: String,
    /// File that receives the shard.
    pub out: String,
    /// Name of the package.
    pub package: String,
}

struct Entry {
    desc: String,
    href: String,
    kind: u64,
    name: String,
    parent: Option<String>,
}

/// Runs the tool with the process arguments and returns the exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("dart_extract", usage(), parse, run, args)
}

/// Returns the usage text.
#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: dart_extract --index FILE --package NAME --out FILE"
}

/// Parses the command line flags.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = documentation_ir::tool::flags(args, &["--index", "--package", "--out"])?;
    let index = flags.one("--index")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    Ok(Options {
        index,
        out,
        package,
    })
}

/// Reads the index and writes the shard.
#[inline]
pub fn run(options: &Options) -> Result<(), DartExtractError> {
    let json = path_io::read_to_string(Path::new(&options.index)).map_err(DartExtractError::Io)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(DartExtractError::Write)
}

fn entry(value: &Value, at: &str) -> Result<Entry, DartExtractError> {
    let object = value
        .as_object()
        .ok_or_else(|| DartExtractError::NotAnObject { at: at.to_owned() })?;
    let parent = match object.get("enclosedBy") {
        None | Some(&Value::Null) => None,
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
    let name = text("name")?;
    let kind = json::number(object, "kind", at).map_err(DartExtractError::Json)?;
    let href = text("href")?;
    let desc = text("desc").unwrap_or_default();
    Ok(Entry {
        desc,
        href,
        kind,
        name,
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
}

/// Converts the index JSON of a package into the IR.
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
    let by_href: BTreeMap<&str, &Entry> = entries
        .iter()
        .map(|item| (item.href.as_str(), item))
        .collect();

    let prefix = format!("{LANGUAGE}:{package}:");
    let mut ids: BTreeMap<&str, String> = BTreeMap::new();
    let mut symbols = Vec::new();
    for entry in &entries {
        let parent = match entry.parent.as_ref() {
            Some(href) => Some(*by_href.get(href.as_str()).ok_or_else(|| {
                DartExtractError::UnknownParent {
                    href: href.clone(),
                    name: entry.name.clone(),
                }
            })?),
            None => None,
        };
        let Some((kind, keyword)) = kind_of(entry.kind, parent.map(|item| item.kind)) else {
            continue;
        };
        if parent.is_some_and(|item| item.kind == 11)
            && OBJECT_MEMBERS.contains(&entry.name.as_str())
        {
            continue;
        }
        let segment = documentation_ir::escape_segment(&entry.name);
        let qualified = match parent.and_then(|item| ids.get(item.href.as_str())) {
            Some(parent_id) => format!("{parent_id}.{segment}"),
            None if parent.is_some() => continue,
            None => segment,
        };
        let _unused = ids.insert(entry.href.as_str(), qualified.clone());
        let member_of = parent
            .and_then(|item| ids.get(item.href.as_str()))
            .map(|id| format!("{prefix}{id}"))
            .into_iter()
            .collect::<Vec<_>>();
        let mut extensions = vec![extension(KEY_CONFIG, CONFIG)];
        if entry.desc.is_empty() {
            extensions.push(extension(KEY_INCOMPLETE, "doc"));
        }
        symbols.push(Symbol {
            id: format!("{prefix}{qualified}"),
            kind: i32::from(kind),
            signature_text: format!("{keyword} {}", entry.name),
            doc_markdown: entry.desc.trim().to_owned(),
            visibility: i32::from(Visibility::Public),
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
    symbols.sort_by(|item, right| item.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(DartExtractError::InvalidIr)?;
    Ok(shard)
}
