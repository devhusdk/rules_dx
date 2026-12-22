use std::path::Path;

use documentation_ir::json::{JsonError, array, number, string, strings};
use documentation_ir::proto::{DocIr, Param, Relations, SourceRef, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{
    PathIoError, ShardOptions, WriteShardError, parse_shard_options, path_io,
};
use documentation_ir::{extension, is_valid_package, normalize_text, sorted_shard};
use serde_json::Value;

const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "beam.config";
const KEY_INCOMPLETE: &str = "beam.incomplete";

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BeamExtractError {
    #[error("{at} has an empty module or name")]
    EmptyName { at: String },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("invalid package '{package}'")]
    InvalidPackage { package: String },
    #[error(transparent)]
    Json(#[from] JsonError),
    #[error("driver JSON is malformed: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("driver JSON lists no public {language} API of package '{package}'")]
    NoPublicApi { language: String, package: String },
    #[error("{at} is not an object")]
    NotObject { at: String },
    #[error(transparent)]
    Read(PathIoError),
    #[error("{at} has unknown kind '{kind}'")]
    UnknownKind { at: String, kind: String },
    #[error("driver JSON has unknown language '{language}'")]
    UnknownLanguage { language: String },
    #[error("driver JSON format {found} is not supported, expected {FORMAT}")]
    UnsupportedFormat { found: u64 },
    #[error(transparent)]
    Write(WriteShardError),
}

#[inline]
pub fn run(options: &ShardOptions) -> Result<(), BeamExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(BeamExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(BeamExtractError::Write)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("beam_extract", usage(), parse_shard_options, run, args)
}

#[inline]
#[must_use]
pub const fn usage() -> &'static str {
    "usage: beam_extract --json FILE --package NAME --out FILE"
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
        .map(documentation_ir::escape_segment)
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
                documentation_ir::escape_segment(&name)
            ),
            format!("{module}.{name}/{arity}"),
            vec![owner],
        )
    };
    let doc = normalize_text(&string(item, "doc", &at)?);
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

#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, BeamExtractError> {
    if !is_valid_package(package) {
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
    sorted_shard(&language, package, symbols).map_err(BeamExtractError::InvalidIr)
}

#[cfg(test)]
mod lib_tests;
