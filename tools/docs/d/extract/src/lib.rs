//! Converts LDC compiler JSON into a documentation IR shard.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::fmt::{self, Write as _};
use core::error::Error;
use core::mem;
use std::path::Path;

use documentation_ir::proto::{
    DocIr, Extension, Param, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{
    FlagError, PathIoError, Source, SourcesError, WriteShardError, parse_sources, path_io,
};
use serde_json::Value;

const KEY_CONFIG: &str = "d.config";
const LANGUAGE: &str = "d";

/// Why a D extraction failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum DExtractError {
    /// The IR validator rejected the shard.
    InvalidIr(documentation_ir::Error),
    /// The compiler JSON does not parse.
    Malformed(serde_json::Error),
    /// A module has no name.
    NoModuleName {
        /// The module's source file.
        file: String,
    },
    /// The compiler JSON is not an array.
    NotArray,
    /// A module's file is missing from the sources manifest.
    NotInManifest {
        /// The module's source file.
        file: String,
    },
    /// An input file could not be read.
    Read(PathIoError),
    /// The sources manifest is invalid.
    Sources(SourcesError),
    /// The shard could not be written.
    Write(WriteShardError),
}

/// Parsed command-line flags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// Path of the compiler JSON input.
    pub api: String,
    /// Extra configuration text recorded in the shard.
    pub config: String,
    /// Path of the shard output.
    pub out: String,
    /// Package the modules belong to.
    pub package: String,
    /// Path of the sources manifest.
    pub sources: String,
}

/// Doc-comment sections of one declaration.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Sections {
    /// Example code blocks.
    pub examples: Vec<String>,
    /// Parameter docs by name.
    pub params: BTreeMap<String, String>,
    /// Return value docs.
    pub returns: Option<String>,
    /// Summary text before any heading.
    pub summary: String,
}

impl fmt::Display for DExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidIr(ref error) => {
                f.write_str("invalid IR: ")?;
                fmt::Debug::fmt(error, f)
            }
            Self::Malformed(ref error) => write!(f, "bad JSON: {error}"),
            Self::NoModuleName { ref file } => write!(f, "module in '{file}' has no name"),
            Self::NotArray => f.write_str("compiler JSON is not an array"),
            Self::NotInManifest { ref file } => {
                write!(f, "module file '{file}' is not in the srcs manifest")
            }
            Self::Read(ref error) => error.fmt(f),
            Self::Sources(ref error) => error.fmt(f),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for DExtractError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Malformed(ref error) => Some(error),
            Self::Read(ref error) => Some(error),
            Self::Sources(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::InvalidIr(_)
            | Self::NoModuleName { .. }
            | Self::NotArray
            | Self::NotInManifest { .. } => None,
        }
    }
}

impl Sections {
    /// Splits a doc comment into summary, params, returns and examples.
    #[inline]
    #[must_use]
    pub fn parse(comment: &str) -> Self {
        let normalized = comment.replace("\r\n", "\n");
        let mut sections = Self::default();
        let mut mode = "";
        let mut summary: Vec<&str> = Vec::new();
        let mut returns: Vec<&str> = Vec::new();
        let mut example: Vec<&str> = Vec::new();
        let mut last_param: Option<String> = None;
        for line in normalized.lines() {
            if let Some(rest) = line.trim().strip_prefix("Returns:")
                && !rest.trim().is_empty()
            {
                mode = "returns";
                returns.push(rest.trim());
                continue;
            }
            let heading = line.trim().strip_suffix(':').map(str::trim);
            match heading {
                Some("Params") => {
                    mode = "params";
                    continue;
                }
                Some("Returns") => {
                    mode = "returns";
                    continue;
                }
                Some("Examples" | "Example") => {
                    mode = "examples";
                    continue;
                }
                _ => {}
            }
            match mode {
                "params" => {
                    if let Some((name, doc)) = line.split_once(" = ")
                        && !name.trim().is_empty()
                        && !name.trim().contains(char::is_whitespace)
                    {
                        last_param = Some(name.trim().to_owned());
                        let _previous: Option<String> = sections
                            .params
                            .insert(name.trim().to_owned(), doc.trim().to_owned());
                        continue;
                    }
                    if let Some(name) = last_param.as_ref()
                        && let Some(doc) = sections.params.get_mut(name)
                        && !line.trim().is_empty()
                    {
                        doc.push(' ');
                        doc.push_str(line.trim());
                    }
                }
                "returns" => returns.push(line),
                "examples" => example.push(line),
                _ => summary.push(line),
            }
        }
        summary.join("\n").trim().clone_into(&mut sections.summary);
        let returns_text = returns.join("\n").trim().to_owned();
        if !returns_text.is_empty() {
            sections.returns = Some(returns_text);
        }
        let example_text = example.join("\n").trim().to_owned();
        if !example_text.is_empty() {
            sections.examples.push(format!("```d\n{example_text}\n```"));
        }
        sections
    }
}

/// Parses the command-line flags.
///
/// # Errors
///
/// Returns a [`FlagError`] when a flag is missing or unknown.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = documentation_ir::tool::flags(
        args,
        &["--api", "--sources", "--out", "--package", "--config"],
    )?;
    let api = flags.one("--api")?;
    let sources = flags.one("--sources")?;
    let out = flags.one("--out")?;
    let package = flags.one("--package")?;
    let config = flags.optional("--config")?.unwrap_or_default();
    Ok(Options {
        api,
        config,
        out,
        package,
        sources,
    })
}

/// Reads the inputs, converts them and writes the shard.
///
/// # Errors
///
/// Returns a [`DExtractError`] when reading, converting or writing fails.
#[inline]
pub fn run(options: &Options) -> Result<(), DExtractError> {
    let read = |path: &str| path_io::read_to_string(Path::new(path)).map_err(DExtractError::Read);
    let json = read(&options.api)?;
    let sources = parse_sources(&read(&options.sources)?).map_err(DExtractError::Sources)?;
    let mut texts = BTreeMap::new();
    for source in &sources {
        let _previous: Option<String> =
            texts.insert(source.exec_path.clone(), read(&source.exec_path)?);
    }
    let shard = convert(&json, &sources, &texts, &options.package, &options.config)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(DExtractError::Write)
}

/// Runs the extractor and returns the process exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("d_extract", usage(), parse, run, args)
}

/// The usage line.
#[inline]
#[must_use]
pub const fn usage() -> &'static str {
    "usage: d_extract --api FILE --sources FILE --out FILE --package NAME [--config TEXT]"
}

struct Context<'ctx> {
    config: String,
    package: &'ctx str,
    sources: &'ctx [Source],
    texts: &'ctx BTreeMap<String, String>,
}

/// Converts compiler JSON into a validated shard for `package`.
///
/// # Errors
///
/// Returns a [`DExtractError`] when the JSON is malformed or a module is
/// unnamed or missing from the manifest.
#[inline]
pub fn convert(
    json: &str,
    sources: &[Source],
    texts: &BTreeMap<String, String>,
    package: &str,
    config: &str,
) -> Result<DocIr, DExtractError> {
    let root: Value = serde_json::from_str(json).map_err(DExtractError::Malformed)?;
    let modules = root.as_array().ok_or(DExtractError::NotArray)?;
    let mut text = format!("ldc-json=1;package={package}");
    if !config.is_empty() {
        write!(text, ";config={config}").unwrap_or_default();
    }
    let context = Context {
        config: text,
        package,
        sources,
        texts,
    };
    let mut symbols = Vec::new();
    for module in modules
        .iter()
        .filter(|node| text_of(node, "kind") == "module")
    {
        let file = text_of(module, "file");
        let Some(source) = sources.iter().find(|candidate| candidate.exec_path == file) else {
            return Err(DExtractError::NotInManifest {
                file: file.to_owned(),
            });
        };
        let name = text_of(module, "name");
        if name.is_empty() {
            return Err(DExtractError::NoModuleName {
                file: file.to_owned(),
            });
        }
        let id = qualified("", name);
        symbols.push(symbol(
            &context,
            module,
            source,
            &id,
            SymbolKind::Module,
            name,
        ));
        members(&context, module, source, &id, false, &mut symbols);
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for symbol in &mut symbols {
        let count = seen.entry(symbol.id.clone()).or_insert(0);
        *count = count.saturating_add(1);
        if *count > 1 {
            symbol.id = format!("{}@{}", symbol.id, count);
        }
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(DExtractError::InvalidIr)?;
    Ok(shard)
}

fn text_of<'val>(value: &'val Value, key: &str) -> &'val str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn qualified(parent: &str, name: &str) -> String {
    let escaped = name
        .split('.')
        .map(documentation_ir::escape_id_segment)
        .collect::<Vec<_>>()
        .join(".");
    if parent.is_empty() {
        escaped
    } else {
        format!("{parent}.{escaped}")
    }
}

fn is_public(value: &Value) -> bool {
    matches!(text_of(value, "protection"), "" | "public")
}

fn storage(value: &Value, class: &str) -> bool {
    value
        .get("storageClass")
        .and_then(Value::as_array)
        .is_some_and(|all| all.iter().any(|item| item.as_str() == Some(class)))
}

fn members(
    context: &Context<'_>,
    parent: &Value,
    source: &Source,
    parent_id: &str,
    in_aggregate: bool,
    out: &mut Vec<Symbol>,
) {
    let Some(children) = parent.get("members").and_then(Value::as_array) else {
        return;
    };
    for child in children.iter().filter(|child| is_public(child)) {
        let name = text_of(child, "name");
        if name.is_empty() {
            continue;
        }
        let kind = match text_of(child, "kind") {
            "function" if in_aggregate => SymbolKind::Method,
            "function" => SymbolKind::Function,
            "constructor" => SymbolKind::Method,
            "class" | "struct" | "union" => SymbolKind::Class,
            "interface" => SymbolKind::Interface,
            "enum" => SymbolKind::Enum,
            "enum member" => SymbolKind::EnumVariant,
            "alias" => SymbolKind::TypeAlias,
            "variable" if storage(child, "enum") || storage(child, "immutable") => {
                SymbolKind::Constant
            }
            "variable" if in_aggregate => SymbolKind::Field,
            "variable" => SymbolKind::Variable,
            "template" => template_kind(child),
            _ => continue,
        };
        let id = qualified(parent_id, name);
        let aggregate = matches!(
            kind,
            SymbolKind::Class | SymbolKind::Interface | SymbolKind::Enum
        );
        out.push(symbol(context, child, source, &id, kind, name));
        if aggregate {
            members(context, child, source, &id, true, out);
            continue;
        }
        if text_of(child, "kind") == "template" {
            for inner in child
                .get("members")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|inner| text_of(inner, "name") == name)
            {
                members(context, inner, source, &id, true, out);
            }
        }
    }
}

fn template_kind(template: &Value) -> SymbolKind {
    let inner = template
        .get("members")
        .and_then(Value::as_array)
        .and_then(|all| {
            all.iter()
                .find(|member| text_of(member, "name") == text_of(template, "name"))
        });
    match inner.map(|member| text_of(member, "kind")) {
        Some("function") => SymbolKind::Function,
        Some("class" | "struct" | "union") => SymbolKind::Class,
        Some("interface") => SymbolKind::Interface,
        _ => SymbolKind::Macro,
    }
}

fn symbol(
    context: &Context<'_>,
    node: &Value,
    source: &Source,
    id: &str,
    kind: SymbolKind,
    name: &str,
) -> Symbol {
    let line = node.get("line").and_then(Value::as_u64).unwrap_or(1).max(1);
    let text = context
        .sources
        .iter()
        .find(|candidate| candidate.exec_path == source.exec_path)
        .and_then(|candidate| context.texts.get(&candidate.exec_path))
        .map_or("", String::as_str);
    let docs = Sections::parse(text_of(node, "comment"));
    let signature = match kind {
        SymbolKind::Module => format!("module {name};"),
        SymbolKind::EnumVariant => node
            .get("value")
            .and_then(Value::as_str)
            .map_or_else(|| name.to_owned(), |value| format!("{name} = {value}")),
        SymbolKind::Unspecified
        | SymbolKind::Class
        | SymbolKind::Interface
        | SymbolKind::Function
        | SymbolKind::Method
        | SymbolKind::Field
        | SymbolKind::Property
        | SymbolKind::Constant
        | SymbolKind::Enum
        | SymbolKind::TypeAlias
        | SymbolKind::Macro
        | SymbolKind::Variable
        | SymbolKind::Component
        | SymbolKind::Event
        | SymbolKind::Slot => declaration(text, usize::try_from(line).unwrap_or(usize::MAX)),
    };
    let params = parameter_names(node)
        .into_iter()
        .map(|param| {
            let r#type = parameter_type(&signature, &param);
            let doc = docs.params.get(&param).cloned().unwrap_or_default();
            Param {
                name: param,
                r#type,
                doc,
            }
        })
        .collect();
    let returns = docs.returns.clone().map(|doc| Returns {
        r#type: String::new(),
        doc,
    });
    Symbol {
        id: format!("{LANGUAGE}:{}:{id}", context.package),
        kind: i32::from(kind),
        signature_text: signature,
        doc_markdown: docs.summary,
        params,
        returns,
        examples: docs.examples,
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

fn parameter_names(node: &Value) -> Vec<String> {
    if !matches!(text_of(node, "kind"), "function" | "constructor") {
        return Vec::new();
    }
    node.get("parameters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|param| text_of(param, "name").to_owned())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Joins the declaration starting at `line` into one whitespace-normalized string.
#[inline]
#[must_use]
pub fn declaration(text: &str, line: usize) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut previous = ' ';
    'lines: for source_line in text.lines().skip(line.saturating_sub(1)).take(16) {
        for ch in source_line.chars() {
            match ch {
                '(' | '[' => depth = depth.saturating_add(1),
                ')' | ']' => depth = depth.saturating_sub(1),
                '{' | ';' if depth == 0 => break 'lines,
                '>' if depth == 0 && previous == '=' => {
                    let _popped: Option<char> = out.pop();
                    break 'lines;
                }
                _ => {}
            }
            out.push(ch);
            previous = ch;
        }
        out.push(' ');
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parameter_type(signature: &str, name: &str) -> String {
    let Some((_, inside)) = signature.split_once('(') else {
        return String::new();
    };
    let mut depth = 0usize;
    let mut current = String::new();
    let mut parts: Vec<String> = Vec::new();
    for ch in inside.chars() {
        match ch {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' if depth == 0 => break,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    parts.push(current);
    for part in parts {
        let declared = part.split('=').next().unwrap_or_default().trim();
        if let Some((kind, last)) = declared.rsplit_once(char::is_whitespace)
            && last == name
        {
            return kind.trim().to_owned();
        }
    }
    String::new()
}

#[cfg(test)]
mod lib_tests;
