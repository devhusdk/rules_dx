//! Converts Elixir and Erlang driver JSON into a documentation IR shard.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::fmt;
use core::error::Error;
use std::path::Path;

use documentation_ir::json::{JsonError, array, number, string, strings};
use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::Value;

const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "beam.config";
const KEY_INCOMPLETE: &str = "beam.incomplete";

/// Why a BEAM extraction failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum BeamExtractError {
    /// The symbol has an empty module or name.
    EmptyName {
        /// Location of the symbol.
        at: String,
    },
    /// The IR validator rejected the shard.
    InvalidIr(documentation_ir::Error),
    /// The package name is empty or contains `:` or whitespace.
    InvalidPackage {
        /// The rejected package name.
        package: String,
    },
    /// A JSON accessor failed.
    Json(JsonError),
    /// The driver JSON does not parse.
    Malformed(serde_json::Error),
    /// The package lists no public API.
    NoPublicApi {
        /// The language of the driver JSON.
        language: String,
        /// The requested package.
        package: String,
    },
    /// A JSON value that must be an object is not.
    NotObject {
        /// Location of the value.
        at: String,
    },
    /// The input file could not be read.
    Read(PathIoError),
    /// The symbol has an unknown `kind`.
    UnknownKind {
        /// Location of the symbol.
        at: String,
        /// The unknown kind.
        kind: String,
    },
    /// The driver language is neither Elixir nor Erlang.
    UnknownLanguage {
        /// The unknown language.
        language: String,
    },
    /// The driver JSON format version is not supported.
    UnsupportedFormat {
        /// The format version found.
        found: u64,
    },
    /// The shard could not be written.
    Write(WriteShardError),
}

/// Parsed command-line flags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// Path of the driver JSON input.
    pub json: String,
    /// Path of the shard output.
    pub out: String,
    /// Package the symbols belong to.
    pub package: String,
}

impl fmt::Display for BeamExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::EmptyName { ref at } => write!(f, "{at} has an empty module or name"),
            Self::InvalidIr(ref error) => {
                f.write_str("invalid IR: ")?;
                fmt::Debug::fmt(error, f)
            }
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Json(ref error) => error.fmt(f),
            Self::Malformed(ref error) => write!(f, "driver JSON is malformed: {error}"),
            Self::NoPublicApi {
                ref language,
                ref package,
            } => write!(
                f,
                "driver JSON lists no public {language} API of package '{package}'"
            ),
            Self::NotObject { ref at } => write!(f, "{at} is not an object"),
            Self::Read(ref error) => error.fmt(f),
            Self::UnknownKind { ref at, ref kind } => {
                write!(f, "{at} has unknown kind '{kind}'")
            }
            Self::UnknownLanguage { ref language } => {
                write!(f, "driver JSON has unknown language '{language}'")
            }
            Self::UnsupportedFormat { found } => write!(
                f,
                "driver JSON format {found} is not supported, expected {FORMAT}"
            ),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for BeamExtractError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Json(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Read(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::EmptyName { at: _ }
            | Self::InvalidIr(_)
            | Self::InvalidPackage { package: _ }
            | Self::NoPublicApi {
                language: _,
                package: _,
            }
            | Self::NotObject { at: _ }
            | Self::UnknownKind { at: _, kind: _ }
            | Self::UnknownLanguage { language: _ }
            | Self::UnsupportedFormat { found: _ } => None,
        }
    }
}

impl From<JsonError> for BeamExtractError {
    #[inline]
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

/// Parses the command-line flags.
///
/// # Errors
///
/// Returns a [`FlagError`] when a flag is missing or unknown.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = documentation_ir::tool::flags(args, &["--json", "--package", "--out"])?;
    Ok(Options {
        json: flags.one("--json")?,
        package: flags.one("--package")?,
        out: flags.one("--out")?,
    })
}

/// Reads the driver JSON, converts it and writes the shard.
///
/// # Errors
///
/// Returns a [`BeamExtractError`] when reading, converting or writing fails.
#[inline]
pub fn run(options: &Options) -> Result<(), BeamExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(BeamExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(BeamExtractError::Write)
}

/// Runs the extractor and returns the process exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("beam_extract", usage(), parse, run, args)
}

/// The usage line.
#[inline]
#[must_use]
pub const fn usage() -> &'static str {
    "usage: beam_extract --json FILE --package NAME --out FILE"
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn kind_of(kind: &str, at: &str) -> Result<SymbolKind, BeamExtractError> {
    Ok(match kind {
        "module" => SymbolKind::Module,
        "function" => SymbolKind::Function,
        "macro" => SymbolKind::Macro,
        "type" => SymbolKind::TypeAlias,
        "callback" => SymbolKind::Method,
        other => {
            return Err(BeamExtractError::UnknownKind {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    })
}

fn module_id(prefix: &str, module: &str) -> String {
    let segments: Vec<String> = module
        .split('.')
        .map(documentation_ir::escape_id_segment)
        .collect();
    format!("{prefix}{}", segments.join("."))
}

fn symbol(
    index: usize,
    value: &Value,
    prefix: &str,
    config: &str,
) -> Result<Symbol, BeamExtractError> {
    let at = format!("driver JSON symbol {index}");
    let item = value
        .as_object()
        .ok_or_else(|| BeamExtractError::NotObject { at: at.clone() })?;
    let kind_name = string(item, "kind", &at)?;
    let kind = kind_of(&kind_name, &at)?;
    let module = string(item, "module", &at)?;
    let name = string(item, "name", &at)?;
    if module.is_empty() || (kind != SymbolKind::Module && name.is_empty()) {
        return Err(BeamExtractError::EmptyName { at });
    }
    let arity = number(item, "arity", &at)?;
    let owner = module_id(prefix, &module);
    let (id, display, member_of) = if kind == SymbolKind::Module {
        (owner, module, Vec::new())
    } else {
        (
            format!(
                "{owner}.{}@{kind_name}-{arity}",
                documentation_ir::escape_id_segment(&name)
            ),
            format!("{module}.{name}/{arity}"),
            vec![owner],
        )
    };
    let doc = normalize(&string(item, "doc", &at)?);
    let mut incomplete = Vec::new();
    if doc.is_empty() {
        incomplete.push("doc".to_owned());
    }
    let params = strings(item, "params", &at)?
        .into_iter()
        .map(|param| Param {
            name: param,
            ..Param::default()
        })
        .collect();
    let file = string(item, "file", &at)?;
    let mut extensions = vec![extension(KEY_CONFIG, config)];
    if !incomplete.is_empty() {
        extensions.push(extension(KEY_INCOMPLETE, &incomplete.join(";")));
    }
    Ok(Symbol {
        id,
        kind: i32::from(kind),
        signature_text: string(item, "signature", &at)?,
        doc_markdown: doc,
        params,
        source: Some(SourceRef {
            file,
            line: number(item, "line", &at)?,
            generated: item
                .get("generated")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        visibility: i32::from(Visibility::Public),
        relations: if member_of.is_empty() {
            None
        } else {
            Some(Relations {
                member_of,
                ..Relations::default()
            })
        },
        extensions,
        display_name: display,
        ..Symbol::default()
    })
}

/// Converts driver JSON text into a validated shard for `package`.
///
/// # Errors
///
/// Returns a [`BeamExtractError`] when the JSON is malformed, a symbol is
/// invalid, or the package lists no public API.
#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, BeamExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(BeamExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let parsed: Value = serde_json::from_str(json).map_err(BeamExtractError::Malformed)?;
    let at = "driver JSON";
    let root = parsed
        .as_object()
        .ok_or_else(|| BeamExtractError::NotObject { at: at.to_owned() })?;
    match number(root, "format", at)? {
        FORMAT => {}
        found => return Err(BeamExtractError::UnsupportedFormat { found }),
    }
    let language = string(root, "language", at)?;
    if language != "elixir" && language != "erlang" {
        return Err(BeamExtractError::UnknownLanguage { language });
    }
    let config = format!(
        "language={language};tool={};version={};format={FORMAT}",
        string(root, "tool", at)?,
        string(root, "version", at)?
    );
    let prefix = format!("{language}:{package}:");
    let items = array(root, "symbols", at)?;
    let mut symbols = Vec::new();
    for (index, value) in items.iter().enumerate() {
        symbols.push(symbol(index, value, &prefix, &config)?);
    }
    if symbols.is_empty() {
        return Err(BeamExtractError::NoPublicApi {
            language,
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language,
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(BeamExtractError::InvalidIr)?;
    Ok(shard)
}

#[cfg(test)]
mod lib_tests;
