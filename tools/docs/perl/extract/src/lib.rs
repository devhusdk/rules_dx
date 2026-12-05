//! Converts Perl POD JSON into a documentation IR shard.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::fmt;
use core::error::Error;
use std::path::Path;

use documentation_ir::json::{JsonError, boolean, number, string};
use documentation_ir::proto::{
    DocIr, Extension, Relations, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::Value;

const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "perl.config";
const KEY_INCOMPLETE: &str = "perl.incomplete";
const LANGUAGE: &str = "perl";

/// Why a Perl extraction failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum PerlExtractError {
    /// The object has an empty `path`.
    EmptyPath {
        /// Location of the object.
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
    /// The POD JSON does not parse.
    Malformed(serde_json::Error),
    /// The package lists no public API.
    NoPublicApi {
        /// The requested package.
        package: String,
    },
    /// A JSON value that must be an object is not.
    NotObject {
        /// Location of the value.
        at: String,
    },
    /// The `objects` member is missing or not a list.
    ObjectsNotList,
    /// The input file could not be read.
    Read(PathIoError),
    /// The object has an unknown `type`.
    UnknownType {
        /// Location of the object.
        at: String,
        /// The unknown type.
        kind: String,
    },
    /// The object has an unknown `visibility`.
    UnknownVisibility {
        /// Location of the object.
        at: String,
        /// The unknown visibility.
        visibility: String,
    },
    /// The POD JSON format version is not supported.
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
    /// Path of the POD JSON input.
    pub json: String,
    /// Path of the shard output.
    pub out: String,
    /// Package the objects belong to.
    pub package: String,
}

impl fmt::Display for PerlExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::EmptyPath { ref at } => write!(f, "{at} has an empty path"),
            Self::InvalidIr(ref error) => {
                f.write_str("invalid IR: ")?;
                fmt::Debug::fmt(error, f)
            }
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Json(ref error) => error.fmt(f),
            Self::Malformed(ref error) => write!(f, "POD JSON is malformed: {error}"),
            Self::NoPublicApi { ref package } => write!(
                f,
                "POD JSON lists no public Perl API of package '{package}'"
            ),
            Self::NotObject { ref at } => write!(f, "{at} is not an object"),
            Self::ObjectsNotList => f.write_str("POD JSON 'objects' is not a list"),
            Self::Read(ref error) => error.fmt(f),
            Self::UnknownType { ref at, ref kind } => {
                write!(f, "{at} has unknown type '{kind}'")
            }
            Self::UnknownVisibility {
                ref at,
                ref visibility,
            } => {
                write!(f, "{at} has unknown visibility '{visibility}'")
            }
            Self::UnsupportedFormat { found } => write!(
                f,
                "POD JSON format {found} is not supported, expected {FORMAT}"
            ),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for PerlExtractError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Json(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Read(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::EmptyPath { .. }
            | Self::InvalidIr(_)
            | Self::InvalidPackage { .. }
            | Self::NoPublicApi { .. }
            | Self::NotObject { .. }
            | Self::ObjectsNotList
            | Self::UnknownType { .. }
            | Self::UnknownVisibility { .. }
            | Self::UnsupportedFormat { .. } => None,
        }
    }
}

impl From<JsonError> for PerlExtractError {
    #[inline]
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

/// Converts POD JSON text into a validated shard for `package`.
///
/// # Errors
///
/// Returns a [`PerlExtractError`] when the JSON is malformed, an object is
/// invalid, or the package lists no public API.
#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, PerlExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(PerlExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let parsed: Value = serde_json::from_str(json).map_err(PerlExtractError::Malformed)?;
    let root = parsed
        .as_object()
        .ok_or_else(|| PerlExtractError::NotObject {
            at: "POD JSON".to_owned(),
        })?;
    let root_at = "POD JSON";
    match number(root, "format", root_at)? {
        FORMAT => {}
        found => return Err(PerlExtractError::UnsupportedFormat { found }),
    }
    let config = format!("perl={};format={FORMAT}", string(root, "perl", root_at)?);
    let objects = root
        .get("objects")
        .and_then(Value::as_array)
        .ok_or(PerlExtractError::ObjectsNotList)?;
    let prefix = format!("{LANGUAGE}:{package}:");
    let mut symbols = Vec::new();
    for (index, value) in objects.iter().enumerate() {
        let at = format!("POD JSON object {index}");
        let object = value
            .as_object()
            .ok_or_else(|| PerlExtractError::NotObject { at: at.clone() })?;
        let path = string(object, "path", &at)?;
        let namespace = string(object, "namespace", &at)?;
        if path.is_empty() {
            return Err(PerlExtractError::EmptyPath { at });
        }
        let kind = match string(object, "type", &at)?.as_str() {
            "package" => SymbolKind::Module,
            "sub" => SymbolKind::Function,
            other => {
                return Err(PerlExtractError::UnknownType {
                    at,
                    kind: other.to_owned(),
                });
            }
        };
        match string(object, "visibility", &at)?.as_str() {
            "public" => {}
            "private" => continue,
            other => {
                return Err(PerlExtractError::UnknownVisibility {
                    at,
                    visibility: other.to_owned(),
                });
            }
        }
        let doc = normalize(&string(object, "docstring", &at)?);
        let mut extensions = vec![extension(KEY_CONFIG, &config)];
        if doc.is_empty() {
            extensions.push(extension(KEY_INCOMPLETE, "doc"));
        }
        let relations = (!namespace.is_empty()).then(|| Relations {
            member_of: vec![format!("{prefix}{}", qualified(&namespace))],
            implements: Vec::new(),
            reexported_as: Vec::new(),
        });
        symbols.push(Symbol {
            id: format!("{prefix}{}", qualified(&path)),
            kind: i32::from(kind),
            signature_text: string(object, "signature", &at)?,
            doc_markdown: doc,
            source: Some(SourceRef {
                file: string(object, "file", &at)?,
                line: number(object, "line", &at)?,
                generated: boolean(object, "generated", &at)?,
            }),
            visibility: i32::from(Visibility::Public),
            relations,
            extensions,
            display_name: path,
            ..Symbol::default()
        });
    }
    if symbols.is_empty() {
        return Err(PerlExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(PerlExtractError::InvalidIr)?;
    Ok(shard)
}

/// Parses the command-line flags.
///
/// # Errors
///
/// Returns a [`FlagError`] when a flag is missing or unknown.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = documentation_ir::tool::flags(args, &["--json", "--package", "--out"])?;
    let json = flags.one("--json")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    Ok(Options { json, out, package })
}

/// Reads the POD JSON, converts it and writes the shard.
///
/// # Errors
///
/// Returns a [`PerlExtractError`] when reading, converting or writing fails.
#[inline]
pub fn run(options: &Options) -> Result<(), PerlExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(PerlExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(PerlExtractError::Write)
}

/// Runs the extractor and returns the process exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("perl_extract", usage(), parse, run, args)
}

/// The usage line.
#[inline]
#[must_use]
pub const fn usage() -> &'static str {
    "usage: perl_extract --json FILE --package NAME --out FILE"
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn qualified(path: &str) -> String {
    path.split("::")
        .map(documentation_ir::escape_id_segment)
        .collect::<Vec<_>>()
        .join(".")
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

#[cfg(test)]
mod lib_tests;
