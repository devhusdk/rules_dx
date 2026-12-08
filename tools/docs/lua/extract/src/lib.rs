//! The extract crate.

#[cfg(test)]
mod lib_tests;
use core::error::Error;
use documentation_ir::tool;
use std::fmt;

use documentation_ir::json::{JsonError, array, boolean, number, string, strings};
use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

use serde_json::{Map, Value};
const LANGUAGE: &str = "lua";
const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "lua.config";

const KEY_INCOMPLETE: &str = "lua.incomplete";

#[derive(Debug)]
/// The lua extract error.
pub enum LuaExtractError {
    /// The empty name.
    EmptyName {
        /// Where in the input the problem was found.
        at: String,
    },
    /// The invalid ir case.
    InvalidIr(documentation_ir::Error),
    /// The invalid package.
    InvalidPackage {
        /// The package the problem is in.
        package: String,
    },
    /// The json case.
    Json(JsonError),
    /// The malformed case.
    Malformed(serde_json::Error),
    /// The no public api.
    NoPublicApi {
        /// The package the problem is in.
        package: String,
    },
    /// The not object.
    NotObject {
        /// Where in the input the problem was found.
        at: String,
    },
    /// The read case.
    Read(PathIoError),
    /// The unknown item type.
    UnknownItemType {
        /// Where in the input the problem was found.
        at: String,
        /// The kind that is not recognized.
        kind: String,
    },
    /// The unknown module type.
    UnknownModuleType {
        /// Where in the input the problem was found.
        at: String,
        /// The kind that is not recognized.
        kind: String,
    },
    /// The unsupported format.
    UnsupportedFormat {
        /// The format version found in the input.
        found: u64,
    },
    /// The write case.
    Write(WriteShardError),
}

impl fmt::Display for LuaExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Malformed(ref error) => write!(f, "LDoc JSON is malformed: {error}"),
            Self::NotObject { ref at } => write!(f, "{at} is not an object"),
            Self::Json(ref error) => error.fmt(f),
            Self::UnsupportedFormat { found } => write!(
                f,
                "LDoc JSON format {found} is not supported, expected {FORMAT}"
            ),
            Self::UnknownModuleType { ref at, ref kind } => {
                write!(f, "{at} has unknown module type '{kind}'")
            }
            Self::UnknownItemType { ref at, ref kind } => {
                write!(f, "{at} has unknown item type '{kind}'")
            }
            Self::EmptyName { ref at } => write!(f, "{at} has an empty name"),
            Self::NoPublicApi { ref package } => write!(
                f,
                "LDoc JSON lists no public Lua API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for LuaExtractError {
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
            | Self::UnknownModuleType { .. }
            | Self::UnknownItemType { .. }
            | Self::EmptyName { .. }
            | Self::NoPublicApi { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

impl From<JsonError> for LuaExtractError {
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
    /// The package.
    pub package: String,
}

struct Parent<'a> {
    at: &'a str,
    config: &'a str,
    file: &'a str,
    generated: bool,
    id: &'a str,
    name: &'a str,
    prefix: &'a str,
}

#[must_use]
/// Implements run process.
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("lua_extract", usage(), parse, run, args)
}

#[must_use]
/// Implements usage.
#[inline]
pub const fn usage() -> &'static str {
    "usage: lua_extract --json FILE --package NAME --out FILE"
}

/// Implements parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--json", "--package", "--out"])?;
    let json = flags.one("--json")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    Ok(Options { json, out, package })
}

/// Implements run.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn run(options: &Options) -> Result<(), LuaExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(LuaExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    tool::write_shard(&options.out, &shard).map_err(LuaExtractError::Write)
}

fn entries<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    at: &str,
) -> Result<Vec<&'a Map<String, Value>>, LuaExtractError> {
    array(object, key, at)?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value.as_object().ok_or_else(|| LuaExtractError::NotObject {
                at: format!("{at} '{key}' entry {index}"),
            })
        })
        .collect()
}

fn module_kind(name: &str, at: &str) -> Result<Option<SymbolKind>, LuaExtractError> {
    Ok(match name {
        "module" | "script" => Some(SymbolKind::Module),
        "classmod" => Some(SymbolKind::Class),
        "example" | "topic" => None,
        other => {
            return Err(LuaExtractError::UnknownModuleType {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    })
}

fn item_kind(name: &str, item_name: &str, at: &str) -> Result<Option<SymbolKind>, LuaExtractError> {
    Ok(match name {
        "function" if item_name.contains(':') => Some(SymbolKind::Method),
        "function" | "factory" | "constructor" => Some(SymbolKind::Function),
        "table" => Some(SymbolKind::Variable),
        "field" => Some(SymbolKind::Field),
        "lfunction" | "annotation" => None,
        other => {
            return Err(LuaExtractError::UnknownItemType {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    })
}

fn qualified(name: &str) -> String {
    name.split('.')
        .filter(|segment| !segment.is_empty())
        .map(documentation_ir::escape_id_segment)
        .collect::<Vec<_>>()
        .join(".")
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

fn body(summary: &str, description: &str) -> String {
    let summary = normalize(summary);
    let description = normalize(description);
    match (summary.is_empty(), description.is_empty()) {
        (_, true) => summary,
        (true, false) => description,
        (false, false) => format!("{summary}\n\n{description}"),
    }
}

fn local_name<'a>(module: &str, name: &'a str) -> &'a str {
    name.strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('.'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(name)
}

fn member_symbol(
    item: &Map<String, Value>,
    parent: &Parent<'_>,
) -> Result<Option<Symbol>, LuaExtractError> {
    let bare_at = format!("{} item", parent.at);
    let item_name = string(item, "name", &bare_at)?;
    if item_name.is_empty() {
        return Err(LuaExtractError::EmptyName { at: bare_at });
    }
    let item_at = format!("{} item '{item_name}'", parent.at);
    let Some(item_kind) = item_kind(&string(item, "kind", &item_at)?, &item_name, &item_at)? else {
        return Ok(None);
    };
    let short = local_name(parent.name, &item_name);
    let args = string(item, "args", &item_at)?;
    let params: Vec<Param> = entries(item, "params", &item_at)?
        .into_iter()
        .map(|param| {
            Ok(Param {
                name: string(param, "name", &item_at)?,
                r#type: string(param, "type", &item_at)?,
                doc: normalize(&string(param, "doc", &item_at)?),
            })
        })
        .collect::<Result<_, JsonError>>()?;
    let return_entries = entries(item, "returns", &item_at)?;
    let returns = match return_entries.as_slice() {
        [] => None,
        many => Some(Returns {
            r#type: many
                .iter()
                .map(|entry| string(entry, "type", &item_at))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            doc: many
                .iter()
                .map(|raw| string(raw, "doc", &item_at).map(|text| normalize(&text)))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|doc| !doc.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
        }),
    };
    let signature = match item_kind {
        SymbolKind::Function | SymbolKind::Method => {
            format!("function {}.{short}{args}", parent.name)
        }
        SymbolKind::Unspecified
        | SymbolKind::Module
        | SymbolKind::Class
        | SymbolKind::Interface
        | SymbolKind::Field
        | SymbolKind::Property
        | SymbolKind::Constant
        | SymbolKind::Enum
        | SymbolKind::EnumVariant
        | SymbolKind::TypeAlias
        | SymbolKind::Macro
        | SymbolKind::Variable
        | SymbolKind::Component
        | SymbolKind::Event
        | SymbolKind::Slot => format!("{}.{short}", parent.name),
    };
    let mut symbol = symbol(
        format!(
            "{}{}.{}",
            parent.prefix,
            qualified(parent.name),
            qualified(short)
        ),
        item_kind,
        signature,
        short.to_owned(),
        body(
            &string(item, "summary", &item_at)?,
            &string(item, "description", &item_at)?,
        ),
        params,
        returns,
        SourceRef {
            file: parent.file.to_owned(),
            line: number(item, "line", &item_at)?,
            generated: parent.generated,
        },
        Some(parent.id.to_owned()),
        parent.config,
    );
    let examples = strings(item, "usage", &item_at)?;
    symbol.examples = examples.iter().map(|example| normalize(example)).collect();
    Ok(Some(symbol))
}

/// Implements convert.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, LuaExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(LuaExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let parsed: Value = serde_json::from_str(json).map_err(LuaExtractError::Malformed)?;
    let at = "LDoc JSON";
    let root = parsed
        .as_object()
        .ok_or_else(|| LuaExtractError::NotObject { at: at.to_owned() })?;
    match number(root, "format", at)? {
        FORMAT => {}
        found => return Err(LuaExtractError::UnsupportedFormat { found }),
    }
    let config = format!(
        "lua={};ldoc={};format={FORMAT}",
        string(root, "lua", at)?,
        string(root, "ldoc", at)?
    );
    let prefix = format!("{LANGUAGE}:{package}:");
    let mut symbols = Vec::new();
    for module in entries(root, "modules", at)? {
        let module_at = "LDoc JSON module";
        let name = string(module, "name", module_at)?;
        if name.is_empty() {
            return Err(LuaExtractError::EmptyName {
                at: module_at.to_owned(),
            });
        }
        let named_at = format!("{module_at} '{name}'");
        let Some(kind) = module_kind(&string(module, "kind", &named_at)?, &named_at)? else {
            continue;
        };
        let file = string(module, "file", &named_at)?;
        let generated = boolean(module, "generated", &named_at)?;
        let module_id = format!("{prefix}{}", qualified(&name));
        let doc = body(
            &string(module, "summary", &named_at)?,
            &string(module, "description", &named_at)?,
        );
        symbols.push(symbol(
            module_id.clone(),
            kind,
            format!("module {name}"),
            name.clone(),
            doc,
            Vec::new(),
            None,
            SourceRef {
                file: file.clone(),
                line: number(module, "line", &named_at)?,
                generated,
            },
            None,
            &config,
        ));
        let parent = Parent {
            at: &named_at,
            config: &config,
            file: &file,
            generated,
            id: &module_id,
            name: &name,
            prefix: &prefix,
        };
        for item in entries(module, "items", &named_at)? {
            symbols.extend(member_symbol(item, &parent)?);
        }
    }
    if symbols.is_empty() {
        return Err(LuaExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|item, right| item.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(LuaExtractError::InvalidIr)?;
    Ok(shard)
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a distinct input of the call"
)]
fn symbol(
    id: String,
    kind: SymbolKind,
    signature_text: String,
    display_name: String,
    doc: String,
    params: Vec<Param>,
    returns: Option<Returns>,
    source: SourceRef,
    member_of: Option<String>,
    config: &str,
) -> Symbol {
    let mut incomplete = Vec::new();
    if doc.is_empty() {
        incomplete.push("doc");
    }
    let mut extensions = vec![extension(KEY_CONFIG, config)];
    if !incomplete.is_empty() {
        extensions.push(extension(KEY_INCOMPLETE, &incomplete.join(";")));
    }
    Symbol {
        id,
        kind: i32::from(kind),
        signature_text,
        doc_markdown: doc,
        params,
        returns,
        source: Some(source),
        visibility: i32::from(Visibility::Public),
        relations: member_of.map(|parent| Relations {
            member_of: vec![parent],
            implements: Vec::new(),
            reexported_as: Vec::new(),
        }),
        extensions,
        display_name,
        ..Symbol::default()
    }
}
