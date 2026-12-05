//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#[cfg(test)]
mod lib_tests;

extern crate alloc;
use alloc::collections::BTreeSet;
use core::error::Error;
use core::fmt::{self, Write as _};
use documentation_ir::proto::{
    DocIr, Extension, Param, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool;
use documentation_ir::tool::{
    FlagError, PathIoError, Source, SourcesError, WriteShardError, parse_sources, path_io,
};
use serde_json::Value;
use std::path::Path;

const LANGUAGE: &str = "zig";
const KEY_CONFIG: &str = "zig.config";
const SCHEMA: u64 = 1;

/// Zig extract error.
#[derive(Debug)]
#[non_exhaustive]
pub enum ZigExtractError {
    /// Invalid ir.
    InvalidIr(documentation_ir::Error),
    /// Malformed.
    Malformed(serde_json::Error),
    /// No files.
    NoFiles,
    /// Not in manifest.
    NotInManifest(String),
    /// Read.
    Read(PathIoError),
    /// Sources.
    Sources(SourcesError),
    /// Unsupported schema.
    UnsupportedSchema,
    /// Write.
    Write(WriteShardError),
}

impl fmt::Display for ZigExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::Sources(ref error) => error.fmt(f),
            Self::Malformed(ref error) => write!(f, "bad JSON: {error}"),
            Self::UnsupportedSchema => write!(f, "dump schema is not {SCHEMA}"),
            Self::NoFiles => f.write_str("dump has no files"),
            Self::NotInManifest(ref path) => {
                write!(f, "dumped file '{path}' is not in the srcs manifest")
            }
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for ZigExtractError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Read(ref error) => Some(error),
            Self::Sources(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::UnsupportedSchema
            | Self::NoFiles
            | Self::NotInManifest(_)
            | Self::InvalidIr(_) => None,
        }
    }
}

/// Options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// Config.
    pub config: String,
    /// Dump.
    pub dump: String,
    /// Out.
    pub out: String,
    /// Package.
    pub package: String,
    /// Sources.
    pub sources: String,
}

struct Context<'ctx> {
    config: String,
    files: &'ctx [Value],
    package: &'ctx str,
    sources: &'ctx [Source],
}

/// Run process.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("zig_extract", usage(), parse, run, args)
}

/// Usage.
#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: zig_extract --dump FILE --sources FILE --out FILE --package NAME [--config TEXT]"
}

/// Parse.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(
        args,
        &["--dump", "--sources", "--out", "--package", "--config"],
    )?;
    let dump = flags.one("--dump")?;
    let sources = flags.one("--sources")?;
    let out = flags.one("--out")?;
    let package = flags.one("--package")?;
    let config = flags.optional("--config")?.unwrap_or_default();
    Ok(Options {
        config,
        dump,
        out,
        package,
        sources,
    })
}

/// Run.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(options: &Options) -> Result<(), ZigExtractError> {
    let read = |path: &str| path_io::read_to_string(Path::new(path)).map_err(ZigExtractError::Read);
    let json = read(&options.dump)?;
    let sources = parse_sources(&read(&options.sources)?).map_err(ZigExtractError::Sources)?;
    let shard = convert(&json, &sources, &options.package, &options.config)?;
    tool::write_shard(&options.out, &shard).map_err(ZigExtractError::Write)
}

/// Convert.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn convert(
    json: &str,
    sources: &[Source],
    package: &str,
    config: &str,
) -> Result<DocIr, ZigExtractError> {
    let root: Value = serde_json::from_str(json).map_err(ZigExtractError::Malformed)?;
    if root.get("schema").and_then(Value::as_u64) != Some(SCHEMA) {
        return Err(ZigExtractError::UnsupportedSchema);
    }
    let files = root
        .get("files")
        .and_then(Value::as_array)
        .ok_or(ZigExtractError::NoFiles)?;
    let Some(main) = files.first() else {
        return Err(ZigExtractError::NoFiles);
    };
    let mut text = format!("zig-ast={SCHEMA};package={package}");
    if !config.is_empty() {
        write!(text, ";config={config}").unwrap_or_default();
    }
    let context = Context {
        config: text,
        files,
        package,
        sources,
    };
    let mut symbols = Vec::new();
    let mut visited = BTreeSet::new();
    module(
        &context,
        main,
        &documentation_ir::escape_id_segment(package),
        &mut visited,
        &mut symbols,
    )?;
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(ZigExtractError::InvalidIr)?;
    Ok(shard)
}

fn text_of<'val>(value: &'val Value, key: &str) -> &'val str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list<'val>(value: &'val Value, key: &str) -> &'val [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Resolve.
#[must_use]
#[inline]
pub fn resolve(from: &str, target: &str) -> String {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.truncate(parts.len().saturating_sub(1));
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.truncate(parts.len().saturating_sub(1));
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn normalized(path: &str) -> String {
    resolve("x/", path)
}

fn module(
    context: &Context<'_>,
    file: &Value,
    id: &str,
    visited: &mut BTreeSet<String>,
    out: &mut Vec<Symbol>,
) -> Result<(), ZigExtractError> {
    let path = text_of(file, "path");
    if !visited.insert(path.to_owned()) {
        return Ok(());
    }
    let source = source_of(context, path)?;
    let name = id.rsplit('.').next().unwrap_or(id);
    out.push(symbol(
        context,
        source,
        id,
        SymbolKind::Module,
        &format!("@import(\"{name}\")"),
        text_of(file, "doc"),
        1,
    ));
    fields(context, file, source, id, false, out);
    for decl in list(file, "decls")
        .iter()
        .filter(|decl| decl.get("public") == Some(&Value::Bool(true)))
    {
        if text_of(decl, "kind") == "import" {
            let wanted = resolve(path, text_of(decl, "import"));
            let found =
                context.files.iter().skip(1).find(|candidate| {
                    normalized(text_of(candidate, "path")) == normalized(&wanted)
                });
            match (found, dependency(text_of(decl, "import"))) {
                (Some(target), _) => {
                    let child = qualified(id, text_of(decl, "name"));
                    module(context, target, &child, visited, out)?;
                }
                (None, Some(dep)) => dependency_module(context, decl, source, id, dep, out),
                (None, None) => {}
            }
            continue;
        }
        declaration(context, decl, source, id, false, out);
    }
    Ok(())
}

fn dependency(import: &str) -> Option<&str> {
    let builtin = matches!(import, "std" | "builtin" | "root");
    (!import.is_empty()
        && !builtin
        && !Path::new(import)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zig")))
    .then_some(import)
}

fn dependency_module(
    context: &Context<'_>,
    decl: &Value,
    source: &Source,
    parent_id: &str,
    dep: &str,
    out: &mut Vec<Symbol>,
) {
    let name = text_of(decl, "name");
    let target = documentation_ir::escape_id_segment(dep);
    let link = format!(
        "Re-exports [`{dep}`](dx:{LANGUAGE}:{dep}:{target}).",
        dep = dep.replace(['`', '[', ']'], "")
    );
    let own_doc = text_of(decl, "doc").trim();
    let doc = if own_doc.is_empty() {
        link
    } else {
        format!("{own_doc}\n\n{link}")
    };
    out.push(symbol(
        context,
        source,
        &qualified(parent_id, name),
        SymbolKind::Module,
        text_of(decl, "signature"),
        &doc,
        line_of(decl),
    ));
}

fn source_of<'ctx>(
    context: &'ctx Context<'_>,
    path: &str,
) -> Result<&'ctx Source, ZigExtractError> {
    context
        .sources
        .iter()
        .find(|source| source.exec_path == path)
        .ok_or_else(|| ZigExtractError::NotInManifest(path.to_owned()))
}

fn qualified(parent: &str, name: &str) -> String {
    format!("{parent}.{}", documentation_ir::escape_id_segment(name))
}

fn fields(
    context: &Context<'_>,
    parent: &Value,
    source: &Source,
    parent_id: &str,
    variants: bool,
    out: &mut Vec<Symbol>,
) {
    for item in list(parent, "fields") {
        let name = text_of(item, "name");
        if name.is_empty() {
            continue;
        }
        let ty = text_of(item, "type");
        let signature = if ty.is_empty() {
            name.to_owned()
        } else {
            format!("{name}: {ty}")
        };
        let kind = if variants {
            SymbolKind::EnumVariant
        } else {
            SymbolKind::Field
        };
        out.push(symbol(
            context,
            source,
            &qualified(parent_id, name),
            kind,
            &signature,
            text_of(item, "doc"),
            line_of(item),
        ));
    }
}

fn line_of(value: &Value) -> u64 {
    value
        .get("line")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1)
}

fn declaration(
    context: &Context<'_>,
    decl: &Value,
    source: &Source,
    parent_id: &str,
    in_container: bool,
    out: &mut Vec<Symbol>,
) {
    let name = text_of(decl, "name");
    if name.is_empty() {
        return;
    }
    let id = qualified(parent_id, name);
    let kind = match text_of(decl, "kind") {
        "fn" if in_container && first_param_is_self(decl) => SymbolKind::Method,
        "fn" => SymbolKind::Function,
        "struct" | "union" | "opaque" => SymbolKind::Class,
        "enum" | "error" => SymbolKind::Enum,
        "const" => SymbolKind::Constant,
        "var" => SymbolKind::Variable,
        _ => return,
    };
    let mut item = symbol(
        context,
        source,
        &id,
        kind,
        text_of(decl, "signature"),
        text_of(decl, "doc"),
        line_of(decl),
    );
    item.params = list(decl, "params")
        .iter()
        .map(|param| Param {
            name: text_of(param, "name").to_owned(),
            r#type: text_of(param, "type").to_owned(),
            doc: String::new(),
        })
        .collect();
    let returns = text_of(decl, "returns");
    if !returns.is_empty() {
        item.returns = Some(Returns {
            r#type: returns.to_owned(),
            doc: String::new(),
        });
    }
    out.push(item);
    let container = matches!(
        text_of(decl, "kind"),
        "struct" | "union" | "opaque" | "enum"
    );
    if container {
        fields(
            context,
            decl,
            source,
            &id,
            text_of(decl, "kind") == "enum",
            out,
        );
        for member in list(decl, "members")
            .iter()
            .filter(|member| member.get("public") == Some(&Value::Bool(true)))
        {
            if text_of(member, "kind") != "import" {
                declaration(context, member, source, &id, true, out);
            }
        }
    }
}

fn first_param_is_self(decl: &Value) -> bool {
    list(decl, "params")
        .first()
        .is_some_and(|param| matches!(text_of(param, "name"), "self" | "this"))
}

fn symbol(
    context: &Context<'_>,
    source: &Source,
    id: &str,
    kind: SymbolKind,
    signature: &str,
    doc: &str,
    line: u64,
) -> Symbol {
    Symbol {
        id: format!("{LANGUAGE}:{}:{id}", context.package),
        kind: i32::from(kind),
        signature_text: signature.to_owned(),
        doc_markdown: doc.trim().to_owned(),
        source: Some(SourceRef {
            file: source.rel.clone(),
            line,
            generated: source.generated,
        }),
        visibility: i32::from(Visibility::Public),
        relations: None,
        extensions: vec![Extension {
            key: KEY_CONFIG.to_owned(),
            value: context.config.as_bytes().to_vec(),
        }],
        ..Symbol::default()
    }
}
