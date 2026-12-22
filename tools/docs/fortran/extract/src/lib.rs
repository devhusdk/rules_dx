extern crate alloc;

use alloc::collections::BTreeSet;
use std::path::Path;

use documentation_ir::json::{JsonError, array, field, number, string};
use documentation_ir::proto::{
    DocIr, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{
    PathIoError, ShardOptions, WriteShardError, parse_shard_options, path_io,
};
use documentation_ir::{extension, is_valid_package, normalize_text, sorted_shard};
use serde_json::{Map, Value};

const LANGUAGE: &str = "fortran";
const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "fortran.config";
const KEY_INCOMPLETE: &str = "fortran.incomplete";

#[derive(Debug, thiserror::Error)]
pub enum FortranExtractError {
    #[error("{at} has an empty path or name")]
    EmptyPathOrName { at: String },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("invalid package '{package}'")]
    InvalidPackage { package: String },
    #[error(transparent)]
    Json(#[from] JsonError),
    #[error("FORD JSON is malformed: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("FORD JSON lists no public Fortran API of package '{package}'")]
    NoPublicApi { package: String },
    #[error("{at} is not an object")]
    NotObject { at: String },
    #[error(transparent)]
    Read(PathIoError),
    #[error("{at} repeats the path '{path}'")]
    RepeatedPath { at: String, path: String },
    #[error("{at} 'returns' is neither null nor an object")]
    ReturnsNotObject { at: String },
    #[error("{at} has unknown kind '{kind}'")]
    UnknownKind { at: String, kind: String },
    #[error("FORD JSON format {found} is not supported, expected {FORMAT}")]
    UnsupportedFormat { found: u64 },
    #[error(transparent)]
    Write(WriteShardError),
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("fortran_extract", usage(), parse_shard_options, run, args)
}

#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: fortran_extract --json FILE --package NAME --out FILE"
}

#[inline]
pub fn run(options: &ShardOptions) -> Result<(), FortranExtractError> {
    let json =
        path_io::read_to_string(Path::new(&options.json)).map_err(FortranExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(FortranExtractError::Write)
}

fn symbol_id(package: &str, path: &str) -> String {
    let qualified: Vec<String> = path
        .split('.')
        .map(documentation_ir::escape_segment)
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
        let doc = normalize_text(&string(param, "doc", &param_at)?);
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
            let doc = normalize_text(&string(returns, "doc", &returns_at)?);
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

#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, FortranExtractError> {
    if !is_valid_package(package) {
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
        let doc = normalize_text(&string(object, "doc", &at)?);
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
    sorted_shard(LANGUAGE, package, symbols).map_err(FortranExtractError::InvalidIr)
}

#[cfg(test)]
mod lib_tests;
