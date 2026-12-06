//! Extracts the documentation IR from Fortran sources.

extern crate alloc;

use alloc::collections::BTreeSet;
use core::error::Error;
use core::fmt;
use std::path::Path;

use documentation_ir::json::{JsonError, array, field, number, string};
use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::{Map, Value};

const LANGUAGE: &str = "fortran";
const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "fortran.config";
const KEY_INCOMPLETE: &str = "fortran.incomplete";

/// `FortranExtractError`.
#[derive(Debug)]
pub enum FortranExtractError {
    /// `EmptyPathOrName`.
    EmptyPathOrName {
        /// Where in the input the problem was found.
        at: String,
    },
    /// `InvalidIr`.
    InvalidIr(documentation_ir::Error),
    /// `InvalidPackage`.
    InvalidPackage {
        /// The package the problem is in.
        package: String,
    },
    /// Json.
    Json(JsonError),
    /// Malformed.
    Malformed(serde_json::Error),
    /// `NoPublicApi`.
    NoPublicApi {
        /// The package the problem is in.
        package: String,
    },
    /// `NotObject`.
    NotObject {
        /// Where in the input the problem was found.
        at: String,
    },
    /// Read.
    Read(PathIoError),
    /// `RepeatedPath`.
    RepeatedPath {
        /// Where in the input the problem was found.
        at: String,
        /// The repeated path.
        path: String,
    },
    /// `ReturnsNotObject`.
    ReturnsNotObject {
        /// Where in the input the problem was found.
        at: String,
    },
    /// `UnknownKind`.
    UnknownKind {
        /// Where in the input the problem was found.
        at: String,
        /// The kind that is not recognized.
        kind: String,
    },
    /// `UnsupportedFormat`.
    UnsupportedFormat {
        /// The format version found in the input.
        found: u64,
    },
    /// Write.
    Write(WriteShardError),
}

impl fmt::Display for FortranExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Malformed(ref error) => write!(f, "FORD JSON is malformed: {error}"),
            Self::NotObject { ref at } => write!(f, "{at} is not an object"),
            Self::Json(ref error) => error.fmt(f),
            Self::UnsupportedFormat { found } => write!(
                f,
                "FORD JSON format {found} is not supported, expected {FORMAT}"
            ),
            Self::UnknownKind { ref at, ref kind } => {
                write!(f, "{at} has unknown kind '{kind}'")
            }
            Self::ReturnsNotObject { ref at } => {
                write!(f, "{at} 'returns' is neither null nor an object")
            }
            Self::EmptyPathOrName { ref at } => write!(f, "{at} has an empty path or name"),
            Self::RepeatedPath { ref at, ref path } => {
                write!(f, "{at} repeats the path '{path}'")
            }
            Self::NoPublicApi { ref package } => write!(
                f,
                "FORD JSON lists no public Fortran API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for FortranExtractError {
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
            Self::InvalidPackage { .. }
            | Self::NotObject { .. }
            | Self::UnsupportedFormat { .. }
            | Self::UnknownKind { .. }
            | Self::ReturnsNotObject { .. }
            | Self::EmptyPathOrName { .. }
            | Self::RepeatedPath { .. }
            | Self::NoPublicApi { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

impl From<JsonError> for FortranExtractError {
    #[inline]
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

/// Options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Json.
    pub json: String,
    /// Out.
    pub out: String,
    /// Package.
    pub package: String,
}

/// Run process.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("fortran_extract", usage(), parse, run, args)
}

/// Usage.
#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: fortran_extract --json FILE --package NAME --out FILE"
}

/// Parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = documentation_ir::tool::flags(args, &["--json", "--package", "--out"])?;
    let json = flags.one("--json")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    Ok(Options { json, out, package })
}

/// Run.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn run(options: &Options) -> Result<(), FortranExtractError> {
    let json =
        path_io::read_to_string(Path::new(&options.json)).map_err(FortranExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(FortranExtractError::Write)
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

fn symbol_id(package: &str, path: &str) -> String {
    let qualified: Vec<String> = path
        .split('.')
        .map(documentation_ir::escape_id_segment)
        .collect();
    format!("{LANGUAGE}:{package}:{}", qualified.join("."))
}

fn kind_of(kind: &str, signature: &str, at: &str) -> Result<SymbolKind, FortranExtractError> {
    Ok(match kind {
        "module" => SymbolKind::Module,
        "type" => SymbolKind::Class,
        "interface" => SymbolKind::Interface,
        "function" | "subroutine" => SymbolKind::Function,
        "binding" => SymbolKind::Method,
        "component" => SymbolKind::Field,
        "variable" if signature.contains(", parameter") => SymbolKind::Constant,
        "variable" => SymbolKind::Variable,
        other => {
            return Err(FortranExtractError::UnknownKind {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    })
}

fn params(
    object: &Map<String, Value>,
    at: &str,
    incomplete: &mut Vec<String>,
) -> Result<Vec<Param>, FortranExtractError> {
    let list = array(object, "params", at)?;
    let mut undocumented = Vec::new();
    let mut out = Vec::new();
    for (index, value) in list.iter().enumerate() {
        let param_at = format!("{at} param {index}");
        let param = value
            .as_object()
            .ok_or_else(|| FortranExtractError::NotObject {
                at: param_at.clone(),
            })?;
        let name = string(param, "name", &param_at)?;
        let doc = normalize(&string(param, "doc", &param_at)?);
        if doc.is_empty() {
            undocumented.push(name.clone());
        }
        out.push(Param {
            name,
            r#type: string(param, "type", &param_at)?,
            doc,
        });
    }
    if !undocumented.is_empty() {
        incomplete.push(format!("params={}", undocumented.join(",")));
    }
    Ok(out)
}

fn returns(
    object: &Map<String, Value>,
    at: &str,
    incomplete: &mut Vec<String>,
) -> Result<Option<Returns>, FortranExtractError> {
    match *field(object, "returns", at)? {
        Value::Null => Ok(None),
        Value::Object(ref returns) => {
            let returns_at = format!("{at} returns");
            let doc = normalize(&string(returns, "doc", &returns_at)?);
            if doc.is_empty() {
                incomplete.push("return_doc".to_owned());
            }
            Ok(Some(Returns {
                r#type: string(returns, "type", &returns_at)?,
                doc,
            }))
        }
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(FortranExtractError::ReturnsNotObject { at: at.to_owned() })
        }
    }
}

/// Convert.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, FortranExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(FortranExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let parsed: Value = serde_json::from_str(json).map_err(FortranExtractError::Malformed)?;
    let root_at = "FORD JSON";
    let root = parsed
        .as_object()
        .ok_or_else(|| FortranExtractError::NotObject {
            at: root_at.to_owned(),
        })?;
    match number(root, "format", root_at)? {
        FORMAT => {}
        found => return Err(FortranExtractError::UnsupportedFormat { found }),
    }
    let config = format!("ford={};format={FORMAT}", string(root, "ford", root_at)?);
    let objects = array(root, "objects", root_at)?;

    let mut paths = BTreeSet::new();
    let mut symbols = Vec::new();
    for (index, value) in objects.iter().enumerate() {
        let at = format!("FORD JSON object {index}");
        let object = value
            .as_object()
            .ok_or_else(|| FortranExtractError::NotObject { at: at.clone() })?;
        let path = string(object, "path", &at)?;
        let name = string(object, "name", &at)?;
        if path.is_empty() || name.is_empty() {
            return Err(FortranExtractError::EmptyPathOrName { at });
        }
        if !paths.insert(path.clone()) {
            return Err(FortranExtractError::RepeatedPath { at, path });
        }
        let signature = string(object, "signature", &at)?;
        let kind = kind_of(&string(object, "kind", &at)?, &signature, &at)?;
        let mut incomplete = Vec::new();
        let doc = normalize(&string(object, "doc", &at)?);
        if doc.is_empty() {
            incomplete.push("doc".to_owned());
        }
        let params = params(object, &at, &mut incomplete)?;
        let returns = returns(object, &at, &mut incomplete)?;
        let parent = string(object, "parent", &at)?;
        let extends = string(object, "extends", &at)?;
        let mut implements = Vec::new();
        if !extends.is_empty() {
            let module = path.rsplit_once('.').map_or("", |(module, _)| module);
            implements.push(symbol_id(package, &format!("{module}.{extends}")));
        }
        let member_of: Vec<String> = if parent.is_empty() {
            Vec::new()
        } else {
            vec![symbol_id(package, &parent)]
        };
        let relations = if member_of.is_empty() && implements.is_empty() {
            None
        } else {
            Some(Relations {
                member_of,
                implements,
                reexported_as: Vec::new(),
            })
        };
        let mut extensions = vec![extension(KEY_CONFIG, &config)];
        if !incomplete.is_empty() {
            extensions.push(extension(KEY_INCOMPLETE, &incomplete.join(";")));
        }
        symbols.push(Symbol {
            id: symbol_id(package, &path),
            kind: i32::from(kind),
            signature_text: signature,
            doc_markdown: doc,
            params,
            returns,
            source: Some(SourceRef {
                file: string(object, "file", &at)?,
                line: number(object, "line", &at)?,
                generated: false,
            }),
            visibility: i32::from(Visibility::Public),
            relations,
            extensions,
            display_name: path,
            ..Symbol::default()
        });
    }
    if symbols.is_empty() {
        return Err(FortranExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|item, right| item.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(FortranExtractError::InvalidIr)?;
    Ok(shard)
}

#[cfg(test)]
mod lib_tests;
