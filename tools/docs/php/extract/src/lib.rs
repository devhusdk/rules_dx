//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#[cfg(test)]
mod lib_tests;

extern crate alloc;
use alloc::collections::BTreeSet;
use core::error::Error;
use core::fmt::{self, Write as _};
use std::path::Path;

use documentation_ir::json::{JsonError, boolean, field, number, string, strings};
use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::{Map, Value};

use documentation_ir::tool;

const LANGUAGE: &str = "php";
const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "php.config";
const KEY_INCOMPLETE: &str = "php.incomplete";

/// Php extract error.
#[derive(Debug)]
#[non_exhaustive]
pub enum PhpExtractError {
    /// Empty fqsen or name.
    EmptyFqsenOrName(String),
    /// Invalid ir.
    InvalidIr(documentation_ir::Error),
    /// Invalid package.
    InvalidPackage(String),
    /// Json.
    Json(JsonError),
    /// Malformed.
    Malformed(serde_json::Error),
    /// No public api.
    NoPublicApi(String),
    /// Str.
    NotList(String, &'static str),
    /// Not object.
    NotObject(String),
    /// Read.
    Read(PathIoError),
    /// Unknown type.
    UnknownType(String, String),
    /// Unsupported format.
    UnsupportedFormat(u64),
    /// Write.
    Write(WriteShardError),
}

impl fmt::Display for PhpExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::InvalidPackage(ref package) => write!(f, "invalid package '{package}'"),
            Self::Malformed(ref error) => write!(f, "php_dump JSON is malformed: {error}"),
            Self::NotObject(ref at) => write!(f, "{at} is not an object"),
            Self::NotList(ref at, key) => write!(f, "{at} '{key}' is not a list"),
            Self::Json(ref error) => error.fmt(f),
            Self::UnsupportedFormat(found) => write!(
                f,
                "php_dump JSON format {found} is not supported, expected {FORMAT}"
            ),
            Self::UnknownType(ref at, ref kind) => write!(f, "{at} has unknown type '{kind}'"),
            Self::EmptyFqsenOrName(ref at) => write!(f, "{at} has an empty fqsen or name"),
            Self::NoPublicApi(ref package) => write!(
                f,
                "php_dump JSON lists no public PHP API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for PhpExtractError {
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
            Self::Read(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Json(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::InvalidPackage(_)
            | Self::NotObject(_)
            | Self::NotList(..)
            | Self::UnsupportedFormat(_)
            | Self::UnknownType(..)
            | Self::EmptyFqsenOrName(_)
            | Self::NoPublicApi(_)
            | Self::InvalidIr(_) => None,
        }
    }
}

impl From<JsonError> for PhpExtractError {
    #[inline]
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

/// Options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// Json.
    pub json: String,
    /// Out.
    pub out: String,
    /// Package.
    pub package: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tag {
    kind: String,
    name: String,
    text: String,
    types: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Argument {
    by_ref: bool,
    default: String,
    name: String,
    r#type: String,
    variadic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Element {
    description: String,
    file: String,
    fqsen: String,
    generated: bool,
    interfaces: Vec<String>,
    is_abstract: bool,
    is_final: bool,
    is_readonly: bool,
    is_static: bool,
    kind: String,
    line: u64,
    name: String,
    params: Vec<Argument>,
    parent: String,
    return_type: String,
    summary: String,
    superclass: String,
    tags: Vec<Tag>,
    traits: Vec<String>,
    value: String,
    value_type: String,
    visibility: String,
}

fn not_object(at: &str) -> PhpExtractError {
    PhpExtractError::NotObject(at.to_owned())
}

/// Run process.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("php_extract", usage(), parse, run, args)
}

/// Usage.
#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: php_extract --json FILE --package NAME --out FILE"
}

/// Parse.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--json", "--package", "--out"])?;
    let json = flags.one("--json")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    Ok(Options { json, out, package })
}

/// Run.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(options: &Options) -> Result<(), PhpExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(PhpExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    tool::write_shard(&options.out, &shard).map_err(PhpExtractError::Write)
}

fn tags(object: &Map<String, Value>, at: &str) -> Result<Vec<Tag>, PhpExtractError> {
    let list = field(object, "tags", at)?
        .as_array()
        .ok_or_else(|| PhpExtractError::NotList(at.to_owned(), "tags"))?;
    list.iter()
        .enumerate()
        .map(|(index, entry)| {
            let place = format!("{at} tag {index}");
            let tag = entry.as_object().ok_or_else(|| not_object(&place))?;
            Ok(Tag {
                kind: string(tag, "tag", &place)?,
                name: string(tag, "name", &place)?,
                text: string(tag, "text", &place)?,
                types: string(tag, "type", &place)?,
            })
        })
        .collect()
}

fn arguments(object: &Map<String, Value>, at: &str) -> Result<Vec<Argument>, PhpExtractError> {
    let list = field(object, "params", at)?
        .as_array()
        .ok_or_else(|| PhpExtractError::NotList(at.to_owned(), "params"))?;
    list.iter()
        .enumerate()
        .map(|(index, entry)| {
            let place = format!("{at} param {index}");
            let argument = entry.as_object().ok_or_else(|| not_object(&place))?;
            Ok(Argument {
                by_ref: boolean(argument, "by_ref", &place)?,
                default: string(argument, "default", &place)?,
                name: string(argument, "name", &place)?,
                r#type: string(argument, "type", &place)?,
                variadic: boolean(argument, "variadic", &place)?,
            })
        })
        .collect()
}

fn element(value: &Value, at: &str) -> Result<Element, PhpExtractError> {
    let object = value.as_object().ok_or_else(|| not_object(at))?;
    let kind = string(object, "type", at)?;
    if !matches!(
        kind.as_str(),
        "class"
            | "interface"
            | "trait"
            | "enum"
            | "case"
            | "function"
            | "method"
            | "property"
            | "constant"
    ) {
        return Err(PhpExtractError::UnknownType(at.to_owned(), kind));
    }
    let fqsen = string(object, "fqsen", at)?;
    let name = string(object, "name", at)?;
    if fqsen.is_empty() || name.is_empty() {
        return Err(PhpExtractError::EmptyFqsenOrName(at.to_owned()));
    }
    Ok(Element {
        description: string(object, "description", at)?,
        file: string(object, "file", at)?,
        fqsen,
        generated: boolean(object, "generated", at)?,
        interfaces: strings(object, "interfaces", at)?,
        is_abstract: boolean(object, "abstract", at)?,
        is_final: boolean(object, "final", at)?,
        is_readonly: boolean(object, "readonly", at)?,
        is_static: boolean(object, "static", at)?,
        kind,
        line: number(object, "line", at)?,
        name,
        params: arguments(object, at)?,
        parent: string(object, "parent", at)?,
        return_type: string(object, "return_type", at)?,
        summary: string(object, "summary", at)?,
        superclass: string(object, "superclass", at)?,
        tags: tags(object, at)?,
        traits: strings(object, "traits", at)?,
        value: string(object, "value", at)?,
        value_type: string(object, "value_type", at)?,
        visibility: string(object, "visibility", at)?,
    })
}

fn is_container(element: &Element) -> bool {
    matches!(
        element.kind.as_str(),
        "class" | "interface" | "trait" | "enum"
    )
}

fn qualified_name(name: &str) -> String {
    name.trim_matches('\\')
        .trim_end_matches("()")
        .split('\\')
        .map(documentation_ir::escape_id_segment)
        .collect::<Vec<_>>()
        .join(".")
}

fn is_hidden_itself(element: &Element) -> bool {
    element.visibility != "public"
        || element
            .tags
            .iter()
            .any(|tag| tag.kind == "internal" || tag.kind == "ignore")
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

fn doc_markdown(element: &Element) -> String {
    let summary = normalize(&element.summary);
    let description = normalize(&element.description);
    match (summary.is_empty(), description.is_empty()) {
        (_, true) => summary,
        (true, false) => description,
        (false, false) => format!("{summary}\n\n{description}"),
    }
}

fn parameter_text(argument: &Argument) -> String {
    let mut text = String::new();
    if !argument.r#type.is_empty() {
        text.push_str(&argument.r#type);
        text.push(' ');
    }
    if argument.by_ref {
        text.push('&');
    }
    if argument.variadic {
        text.push_str("...");
    }
    text.push('$');
    text.push_str(&argument.name);
    if !argument.default.is_empty() {
        text.push_str(" = ");
        text.push_str(&argument.default);
    }
    text
}

fn modifiers(element: &Element, visibility: bool) -> String {
    let mut text = String::new();
    if element.is_final {
        text.push_str("final ");
    }
    if element.is_abstract {
        text.push_str("abstract ");
    }
    if visibility {
        text.push_str("public ");
    }
    if element.is_static {
        text.push_str("static ");
    }
    if element.is_readonly {
        text.push_str("readonly ");
    }
    text
}

fn list(prefix: &str, names: &[String]) -> String {
    if names.is_empty() {
        String::new()
    } else {
        let escaped: Vec<String> = names.iter().map(|name| format!("\\{name}")).collect();
        format!(" {prefix} {}", escaped.join(", "))
    }
}

fn signature(element: &Element) -> String {
    let name = element.fqsen.trim_matches('\\').trim_end_matches("()");
    match element.kind.as_str() {
        "class" => {
            let mut text = format!("{}class {name}", modifiers(element, false));
            if !element.superclass.is_empty() {
                write!(text, " extends \\{}", element.superclass).unwrap_or_default();
            }
            text.push_str(&list("implements", &element.interfaces));
            text
        }
        "interface" => format!("interface {name}{}", list("extends", &element.interfaces)),
        "trait" => format!("trait {name}"),
        "enum" => {
            let backing = if element.value_type.is_empty() {
                String::new()
            } else {
                format!(": {}", element.value_type)
            };
            format!(
                "enum {name}{backing}{}",
                list("implements", &element.interfaces)
            )
        }
        "case" => {
            if element.value.is_empty() {
                format!("case {}", element.name)
            } else {
                format!("case {} = {}", element.name, element.value)
            }
        }
        "constant" => {
            let prefix = if element.parent.is_empty() {
                String::new()
            } else {
                modifiers(element, true)
            };
            format!("{prefix}const {} = {}", element.name, element.value)
        }
        "property" => {
            let mut text = modifiers(element, true);
            if !element.value_type.is_empty() {
                text.push_str(&element.value_type);
                text.push(' ');
            }
            text.push('$');
            text.push_str(&element.name);
            if !element.value.is_empty() {
                text.push_str(" = ");
                text.push_str(&element.value);
            }
            text
        }
        _ => {
            let prefix = if element.kind == "method" {
                modifiers(element, true)
            } else {
                String::new()
            };
            let params: Vec<String> = element.params.iter().map(parameter_text).collect();
            let mut text = format!("{prefix}function {}({})", element.name, params.join(", "));
            if !is_constructor(element) && !element.return_type.is_empty() {
                write!(text, ": {}", element.return_type).unwrap_or_default();
            }
            text
        }
    }
}

fn is_constructor(element: &Element) -> bool {
    element.kind == "method" && element.name.eq_ignore_ascii_case("__construct")
}

fn kind_of(element: &Element) -> SymbolKind {
    match element.kind.as_str() {
        "class" | "trait" => SymbolKind::Class,
        "interface" => SymbolKind::Interface,
        "enum" => SymbolKind::Enum,
        "case" => SymbolKind::EnumVariant,
        "function" => SymbolKind::Function,
        "method" => SymbolKind::Method,
        "property" => SymbolKind::Property,
        _ => SymbolKind::Constant,
    }
}

fn params_and_incomplete(element: &Element, incomplete: &mut Vec<String>) -> Vec<Param> {
    let mut params = Vec::new();
    let mut undocumented = Vec::new();
    let mut untyped = Vec::new();
    for argument in &element.params {
        let tag = element
            .tags
            .iter()
            .find(|tag| tag.kind == "param" && tag.name == argument.name);
        if tag.is_none() {
            undocumented.push(argument.name.clone());
        }
        let declared = &argument.r#type;
        let documented = tag.map(|found| found.types.as_str()).unwrap_or_default();
        if declared.is_empty() && documented.is_empty() {
            untyped.push(argument.name.clone());
        }
        params.push(Param {
            name: argument.name.clone(),
            r#type: if declared.is_empty() {
                documented.to_owned()
            } else {
                declared.clone()
            },
            doc: tag.map(|found| normalize(&found.text)).unwrap_or_default(),
        });
    }
    if !undocumented.is_empty() {
        incomplete.push(format!("params={}", undocumented.join(",")));
    }
    if !untyped.is_empty() {
        incomplete.push(format!("param_types={}", untyped.join(",")));
    }
    params
}

fn returns_and_incomplete(element: &Element, incomplete: &mut Vec<String>) -> Option<Returns> {
    if !matches!(element.kind.as_str(), "function" | "method") || is_constructor(element) {
        return None;
    }
    let tag = element.tags.iter().find(|tag| tag.kind == "return");
    let documented = tag.map(|found| found.types.as_str()).unwrap_or_default();
    if element.return_type.is_empty() && documented.is_empty() {
        incomplete.push("return_type".to_owned());
    }
    let kind = if element.return_type.is_empty() {
        documented.to_owned()
    } else {
        element.return_type.clone()
    };
    Some(Returns {
        r#type: kind,
        doc: tag.map(|found| normalize(&found.text)).unwrap_or_default(),
    })
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn symbol(
    element: &Element,
    id: String,
    known: &BTreeSet<String>,
    prefix: &str,
    config: &str,
) -> Symbol {
    let mut incomplete = Vec::new();
    let doc = doc_markdown(element);
    if doc.is_empty() {
        incomplete.push("doc".to_owned());
    }
    let callable = matches!(element.kind.as_str(), "function" | "method");
    let params = if callable {
        params_and_incomplete(element, &mut incomplete)
    } else {
        Vec::new()
    };
    let returns = returns_and_incomplete(element, &mut incomplete);
    let member_of: Vec<String> = if element.parent.is_empty() {
        Vec::new()
    } else {
        vec![format!("{prefix}{}", qualified_name(&element.parent))]
    };
    let mut implements: Vec<String> = element
        .interfaces
        .iter()
        .chain(element.traits.iter())
        .map(|name| format!("{prefix}{}", qualified_name(name)))
        .filter(|candidate| known.contains(candidate))
        .collect();
    implements.sort();
    implements.dedup();
    let relations = if member_of.is_empty() && implements.is_empty() {
        None
    } else {
        Some(Relations {
            member_of,
            implements,
            reexported_as: Vec::new(),
        })
    };
    let mut extensions = vec![extension(KEY_CONFIG, config)];
    if !incomplete.is_empty() {
        extensions.push(extension(KEY_INCOMPLETE, &incomplete.join(";")));
    }
    Symbol {
        id,
        kind: i32::from(kind_of(element)),
        signature_text: signature(element),
        doc_markdown: doc,
        params,
        returns,
        source: Some(SourceRef {
            file: element.file.clone(),
            line: element.line,
            generated: element.generated,
        }),
        visibility: i32::from(Visibility::Public),
        relations,
        extensions,
        display_name: if element.parent.is_empty() {
            element
                .fqsen
                .trim_matches('\\')
                .trim_end_matches("()")
                .to_owned()
        } else {
            let sep = if element.kind == "property" {
                "::$"
            } else {
                "::"
            };
            format!("{}{sep}{}", element.parent.trim_matches('\\'), element.name)
        },
        ..Symbol::default()
    }
}

/// Convert.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn convert(json: &str, package: &str) -> Result<DocIr, PhpExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(PhpExtractError::InvalidPackage(package.to_owned()));
    }
    let parsed: Value = serde_json::from_str(json).map_err(PhpExtractError::Malformed)?;
    let at = "php_dump JSON";
    let root = parsed.as_object().ok_or_else(|| not_object(at))?;
    match number(root, "format", at)? {
        FORMAT => {}
        found => return Err(PhpExtractError::UnsupportedFormat(found)),
    }
    let config = format!(
        "php={};phpdocumentor={};format={FORMAT}",
        string(root, "php", at)?,
        string(root, "phpdocumentor", at)?
    );
    let elements: Vec<Element> = field(root, "objects", at)?
        .as_array()
        .ok_or_else(|| PhpExtractError::NotList(at.to_owned(), "objects"))?
        .iter()
        .enumerate()
        .map(|(index, value)| element(value, &format!("php_dump JSON object {index}")))
        .collect::<Result<_, _>>()?;

    let hidden_containers: BTreeSet<&str> = elements
        .iter()
        .filter(|element| is_container(element) && is_hidden_itself(element))
        .map(|element| element.fqsen.as_str())
        .collect();
    let hidden = |element: &Element| {
        is_hidden_itself(element) || hidden_containers.contains(element.parent.as_str())
    };
    let prefix = format!("{LANGUAGE}:{package}:");
    let id_of = |element: &Element| -> String {
        if element.parent.is_empty() {
            format!("{prefix}{}", qualified_name(&element.fqsen))
        } else {
            let name = if element.kind == "property" {
                format!("${}", element.name)
            } else {
                element.name.clone()
            };
            format!(
                "{prefix}{}.{}",
                qualified_name(&element.parent),
                documentation_ir::escape_id_segment(&name)
            )
        }
    };
    let known: BTreeSet<String> = elements
        .iter()
        .filter(|element| is_container(element) && !hidden(element))
        .map(id_of)
        .collect();

    let mut symbols = Vec::new();
    for element in elements.iter().filter(|element| !hidden(element)) {
        symbols.push(symbol(element, id_of(element), &known, &prefix, &config));
    }
    if symbols.is_empty() {
        return Err(PhpExtractError::NoPublicApi(package.to_owned()));
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(PhpExtractError::InvalidIr)?;
    Ok(shard)
}
