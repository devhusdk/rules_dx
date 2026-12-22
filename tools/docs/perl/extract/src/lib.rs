use std::path::Path;

use documentation_ir::json::{JsonError, boolean, number, string};
use documentation_ir::proto::{DocIr, Relations, SourceRef, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{
    PathIoError, ShardOptions, WriteShardError, parse_shard_options, path_io,
};
use documentation_ir::{extension, is_valid_package, normalize_text, sorted_shard};
use serde_json::Value;

const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "perl.config";
const KEY_INCOMPLETE: &str = "perl.incomplete";
const LANGUAGE: &str = "perl";

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PerlExtractError {
    #[error("{at} has an empty path")]
    EmptyPath { at: String },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("invalid package '{package}'")]
    InvalidPackage { package: String },
    #[error(transparent)]
    Json(#[from] JsonError),
    #[error("POD JSON is malformed: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("POD JSON lists no public Perl API of package '{package}'")]
    NoPublicApi { package: String },
    #[error("{at} is not an object")]
    NotObject { at: String },
    #[error("POD JSON 'objects' is not a list")]
    ObjectsNotList,
    #[error(transparent)]
    Read(PathIoError),
    #[error("{at} has unknown type '{kind}'")]
    UnknownType { at: String, kind: String },
    #[error("{at} has unknown visibility '{visibility}'")]
    UnknownVisibility { at: String, visibility: String },
    #[error("POD JSON format {found} is not supported, expected {FORMAT}")]
    UnsupportedFormat { found: u64 },
    #[error(transparent)]
    Write(WriteShardError),
}

#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, PerlExtractError> {
    if !is_valid_package(package) {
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
        let doc = normalize_text(&string(object, "docstring", &at)?);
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
    sorted_shard(LANGUAGE, package, symbols).map_err(PerlExtractError::InvalidIr)
}

#[inline]
pub fn run(options: &ShardOptions) -> Result<(), PerlExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(PerlExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(PerlExtractError::Write)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("perl_extract", usage(), parse_shard_options, run, args)
}

#[inline]
#[must_use]
pub const fn usage() -> &'static str {
    "usage: perl_extract --json FILE --package NAME --out FILE"
}

fn qualified(path: &str) -> String {
    path.split("::")
        .map(documentation_ir::escape_segment)
        .collect::<Vec<_>>()
        .join(".")
}

#[cfg(test)]
mod lib_tests;
