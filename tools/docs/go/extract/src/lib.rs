//! The extract crate.

use core::error::Error;
use core::fmt;
use documentation_ir::tool;
use std::path::Path;

use documentation_ir::json::{JsonError, array, boolean, number, string, strings};
use documentation_ir::proto::{
    DocIr, Extension, Relations, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::{Map, Value};

const LANGUAGE: &str = "go";
const SCHEMA: u64 = 1;
const KEY_CONFIG: &str = "go.config";
const KEY_EXCLUDED: &str = "go.excluded";

#[derive(Debug)]
/// The go extract error.
pub enum GoExtractError {
    /// The empty name.
    EmptyName {
        /// Where in the input the problem was found.
        at: String,
    },
    /// The invalid importpath.
    InvalidImportpath {
        /// The rejected import path.
        importpath: String,
    },
    /// The invalid ir case.
    InvalidIr(documentation_ir::Error),
    /// The json case.
    Json(JsonError),
    /// The malformed case.
    Malformed(serde_json::Error),
    /// The no symbols case.
    NoSymbols,
    /// The not object.
    NotObject {
        /// Where in the input the problem was found.
        at: String,
    },
    /// The read case.
    Read(PathIoError),
    /// The receiver mismatch.
    ReceiverMismatch {
        /// Where in the input the problem was found.
        at: String,
        /// The receiver name that does not match.
        name: String,
    },
    /// The unknown kind.
    UnknownKind {
        /// Where in the input the problem was found.
        at: String,
        /// The kind that is not recognized.
        kind: String,
    },
    /// The unknown type kind.
    UnknownTypeKind {
        /// Where in the input the problem was found.
        at: String,
        /// The type kind that is not recognized.
        type_kind: String,
    },
    /// The unsupported schema.
    UnsupportedSchema {
        /// The schema version found in the input.
        found: u64,
    },
    /// The write case.
    Write(WriteShardError),
}

impl fmt::Display for GoExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::EmptyName { ref at } => write!(f, "{at} has an empty name"),
            Self::InvalidImportpath { ref importpath } => {
                write!(f, "Go doc JSON has an invalid importpath '{importpath}'")
            }
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Json(ref error) => error.fmt(f),
            Self::Malformed(ref error) => write!(f, "Go doc JSON is malformed: {error}"),
            Self::NoSymbols => f.write_str("Go doc JSON lists no exported symbols"),
            Self::NotObject { ref at } => write!(f, "{at} is not an object"),
            Self::Read(ref error) => error.fmt(f),
            Self::ReceiverMismatch { ref at, ref name } => write!(
                f,
                "{at} '{name}' has a receiver that does not match its kind"
            ),
            Self::UnknownKind { ref at, ref kind } => {
                write!(f, "{at} has unknown kind '{kind}'")
            }
            Self::UnknownTypeKind {
                ref at,
                ref type_kind,
            } => {
                write!(f, "{at} has unknown type_kind '{type_kind}'")
            }
            Self::UnsupportedSchema { found } => write!(
                f,
                "Go doc JSON schema {found} is not supported, expected {SCHEMA}"
            ),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for GoExtractError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &'static str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Read(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Json(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::NotObject { .. }
            | Self::UnsupportedSchema { .. }
            | Self::InvalidImportpath { .. }
            | Self::NoSymbols
            | Self::UnknownKind { .. }
            | Self::UnknownTypeKind { .. }
            | Self::EmptyName { .. }
            | Self::ReceiverMismatch { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

impl From<JsonError> for GoExtractError {
    #[inline]
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// The options.
pub struct Options {
    /// The json.
    pub json: String,
    /// The out.
    pub out: String,
}

#[must_use]
/// Implements run process.
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("go_extract", usage(), parse, run, args)
}

#[must_use]
/// Implements usage.
#[inline]
pub const fn usage() -> &'static str {
    "usage: go_extract --json FILE --out FILE"
}

/// Implements parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--json", "--out"])?;
    Ok(Options {
        json: flags.one("--json")?,
        out: flags.one("--out")?,
    })
}

/// Implements run.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn run(options: &Options) -> Result<(), GoExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(GoExtractError::Read)?;
    let shard = convert(&json)?;
    tool::write_shard(&options.out, &shard).map_err(GoExtractError::Write)
}

fn source(object: &Map<String, Value>, at: &str) -> Result<SourceRef, JsonError> {
    Ok(SourceRef {
        file: string(object, "file", at)?,
        line: number(object, "line", at)?,
        generated: boolean(object, "generated", at)?,
    })
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn kind_of(kind: &str, type_kind: &str, at: &str) -> Result<SymbolKind, GoExtractError> {
    Ok(match (kind, type_kind) {
        ("func", _) => SymbolKind::Function,
        ("method", _) => SymbolKind::Method,
        ("field", _) => SymbolKind::Field,
        ("const", _) => SymbolKind::Constant,
        ("var", _) => SymbolKind::Variable,
        ("type", "interface") => SymbolKind::Interface,
        ("type", "alias") => SymbolKind::TypeAlias,
        ("type", "struct" | "other") => SymbolKind::Class,
        ("type", other) => {
            return Err(GoExtractError::UnknownTypeKind {
                at: at.to_owned(),
                type_kind: other.to_owned(),
            });
        }
        (other, _) => {
            return Err(GoExtractError::UnknownKind {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    })
}

fn item_symbol(
    index: usize,
    item: &Value,
    prefix: &str,
    config: &str,
) -> Result<Symbol, GoExtractError> {
    let at = format!("Go doc JSON item {index}");
    let Some(object) = item.as_object() else {
        return Err(GoExtractError::NotObject { at });
    };
    let name = string(object, "name", &at)?;
    let recv = string(object, "recv", &at)?;
    let kind = kind_of(
        &string(object, "kind", &at)?,
        &string(object, "type_kind", &at)?,
        &at,
    )?;
    if name.is_empty() {
        return Err(GoExtractError::EmptyName { at });
    }
    let member = matches!(kind, SymbolKind::Method | SymbolKind::Field);
    if member == recv.is_empty() {
        return Err(GoExtractError::ReceiverMismatch { at, name });
    }
    let (qualified, relations) = if member {
        (
            format!("{recv}.{name}"),
            Some(Relations {
                member_of: vec![format!("{prefix}{recv}")],
                ..Relations::default()
            }),
        )
    } else {
        (name, None)
    };
    Ok(Symbol {
        id: format!("{prefix}{qualified}"),
        kind: i32::from(kind),
        signature_text: string(object, "signature", &at)?,
        doc_markdown: string(object, "doc", &at)?,
        source: Some(source(object, &at)?),
        visibility: i32::from(Visibility::Public),
        relations,
        extensions: vec![extension(KEY_CONFIG, config)],
        ..Symbol::default()
    })
}

/// Implements convert.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn convert(json: &str) -> Result<DocIr, GoExtractError> {
    let at = "Go doc JSON";
    let parsed: Value = serde_json::from_str(json).map_err(GoExtractError::Malformed)?;
    let Some(root) = parsed.as_object() else {
        return Err(GoExtractError::NotObject { at: at.to_owned() });
    };
    match number(root, "schema", at)? {
        SCHEMA => {}
        found => return Err(GoExtractError::UnsupportedSchema { found }),
    }
    let importpath = string(root, "importpath", at)?;
    if importpath.is_empty() || importpath.contains(':') {
        return Err(GoExtractError::InvalidImportpath { importpath });
    }
    let package = string(root, "package", at)?;
    let config = string(root, "config", at)?;
    let excluded = strings(root, "excluded", at)?;
    let prefix = format!("{LANGUAGE}:{importpath}:");
    let mut symbols = vec![Symbol {
        id: format!("{prefix}{package}"),
        kind: i32::from(SymbolKind::Module),
        signature_text: format!("package {package} // import \"{importpath}\""),
        doc_markdown: string(root, "doc", at)?,
        source: Some(source(root, at)?),
        visibility: i32::from(Visibility::Public),
        extensions: vec![
            extension(KEY_CONFIG, &config),
            extension(KEY_EXCLUDED, &excluded.join("\n")),
        ],
        ..Symbol::default()
    }];
    let items = array(root, "items", at)?;
    if items.is_empty() {
        return Err(GoExtractError::NoSymbols);
    }
    for (index, item) in items.iter().enumerate() {
        symbols.push(item_symbol(index, item, &prefix, &config)?);
    }
    symbols.sort_by(|item, right| item.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: importpath,
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(GoExtractError::InvalidIr)?;
    Ok(shard)
}

#[cfg(test)]
mod lib_tests;
