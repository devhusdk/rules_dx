//! Ruby YARD JSON to documentation IR extraction.

extern crate alloc;

#[cfg(test)]
mod lib_tests;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::fmt;
use core::error::Error;
use std::path::Path;

use documentation_ir::json::{JsonError, boolean, field, number, string, strings};
use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{self, FlagError, PathIoError, WriteShardError, path_io};
use serde_json::{Map, Value};

pub use documentation_ir::escape_segment;

const LANGUAGE: &str = "ruby";
const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "ruby.config";
const KEY_INCOMPLETE: &str = "ruby.incomplete";

/// Ruby extract error.
#[derive(Debug)]
#[non_exhaustive]
pub enum RubyExtractError {
    /// Bad attribute.
    BadAttribute {
        /// Where in the input the problem was found.
        at: String,
    },
    /// Empty path or name.
    EmptyPathOrName {
        /// Where in the input the problem was found.
        at: String,
    },
    /// Invalid ir.
    InvalidIr(documentation_ir::Error),
    /// Invalid package.
    InvalidPackage {
        /// The package the problem is in.
        package: String,
    },
    /// Json.
    Json(JsonError),
    /// Malformed.
    Malformed(serde_json::Error),
    /// No public api.
    NoPublicApi {
        /// The package the problem is in.
        package: String,
    },
    /// Not list.
    NotList {
        /// Where in the input the problem was found.
        at: String,
        /// The key whose value is not a list.
        key: &'static str,
    },
    /// Not object.
    NotObject {
        /// Where in the input the problem was found.
        at: String,
    },
    /// Read.
    Read(PathIoError),
    /// Unknown scope.
    UnknownScope {
        /// Where in the input the problem was found.
        at: String,
        /// The scope that is not recognized.
        scope: String,
    },
    /// Unknown type.
    UnknownType {
        /// Where in the input the problem was found.
        at: String,
        /// The kind that is not recognized.
        kind: String,
    },
    /// Unsupported format.
    UnsupportedFormat {
        /// The format version found in the input.
        found: u64,
    },
    /// Write.
    Write(WriteShardError),
}

impl fmt::Display for RubyExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Malformed(ref error) => write!(f, "YARD JSON is malformed: {error}"),
            Self::NotObject { ref at } => write!(f, "{at} is not an object"),
            Self::NotList { ref at, key } => write!(f, "{at} '{key}' is not a list"),
            Self::BadAttribute { ref at } => {
                write!(f, "{at} 'attribute' is neither null nor an object")
            }
            Self::Json(ref error) => error.fmt(f),
            Self::UnsupportedFormat { ref found } => write!(
                f,
                "YARD JSON format {found} is not supported, expected {FORMAT}"
            ),
            Self::UnknownType { ref at, ref kind } => write!(f, "{at} has unknown type '{kind}'"),
            Self::UnknownScope { ref at, ref scope } => {
                write!(f, "{at} has unknown scope '{scope}'")
            }
            Self::EmptyPathOrName { ref at } => write!(f, "{at} has an empty path or name"),
            Self::NoPublicApi { ref package } => write!(
                f,
                "YARD JSON lists no public Ruby API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for RubyExtractError {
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
            | Self::NotList { .. }
            | Self::BadAttribute { .. }
            | Self::UnsupportedFormat { .. }
            | Self::UnknownType { .. }
            | Self::UnknownScope { .. }
            | Self::EmptyPathOrName { .. }
            | Self::NoPublicApi { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

impl From<JsonError> for RubyExtractError {
    #[inline]
    fn from(error: JsonError) -> Self {
        Self::Json(error)
    }
}

/// Options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    /// The json.
    pub json: String,
    /// The out.
    pub out: String,
    /// The package.
    pub package: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tag {
    kind: String,
    name: String,
    text: String,
    types: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Attribute {
    name: String,
    read: bool,
    write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Type {
    Class,
    Constant,
    Method,
    Module,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Object {
    attribute: Option<Attribute>,
    docstring: String,
    file: String,
    generated: bool,
    kind: Type,
    line: u64,
    mixins: Vec<String>,
    name: String,
    namespace: String,
    owner: String,
    parameters: Vec<String>,
    path: String,
    signature: String,
    singleton: bool,
    superclass: String,
    tags: Vec<Tag>,
    value: String,
    visibility: String,
}

struct Draft<'obj> {
    kind: SymbolKind,
    name: String,
    object: &'obj Object,
    signature: String,
}

fn not_object(at: &str) -> RubyExtractError {
    RubyExtractError::NotObject { at: at.to_owned() }
}

/// Runs the tool on command-line arguments and returns the exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("ruby_extract", usage(), parse, run, args)
}

/// Usage line.
#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: ruby_extract --json FILE --package NAME --out FILE"
}

/// Parses the command-line flags.
///
/// # Errors
///
/// Returns an error when a flag is missing or repeated.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--json", "--package", "--out"])?;
    let json = flags.one("--json")?;
    let package = flags.one("--package")?;
    let out = flags.one("--out")?;
    Ok(Options { json, out, package })
}

/// Reads the YARD JSON and writes the shard.
///
/// # Errors
///
/// Returns an error when the JSON cannot be read or the shard cannot be written.
#[inline]
pub fn run(options: &Options) -> Result<(), RubyExtractError> {
    let json = path_io::read_to_string(Path::new(&options.json)).map_err(RubyExtractError::Read)?;
    let shard = convert(&json, &options.package)?;
    tool::write_shard(&options.out, &shard).map_err(RubyExtractError::Write)
}

fn tags(object: &Map<String, Value>, at: &str) -> Result<Vec<Tag>, RubyExtractError> {
    let list = field(object, "tags", at)?
        .as_array()
        .ok_or_else(|| RubyExtractError::NotList {
            at: at.to_owned(),
            key: "tags",
        })?;
    list.iter()
        .enumerate()
        .map(|(index, tag)| {
            let tag_at = format!("{at} tag {index}");
            let fields = tag.as_object().ok_or_else(|| not_object(&tag_at))?;
            let kind = string(fields, "tag", &tag_at)?;
            let name = string(fields, "name", &tag_at)?;
            let types = strings(fields, "types", &tag_at)?;
            let text = string(fields, "text", &tag_at)?;
            Ok(Tag {
                kind,
                name,
                text,
                types,
            })
        })
        .collect()
}

fn attribute(object: &Map<String, Value>, at: &str) -> Result<Option<Attribute>, RubyExtractError> {
    match *field(object, "attribute", at)? {
        Value::Null => Ok(None),
        Value::Object(ref attribute) => {
            let attribute_at = format!("{at} attribute");
            Ok(Some(Attribute {
                name: string(attribute, "name", &attribute_at)?,
                read: boolean(attribute, "read", &attribute_at)?,
                write: boolean(attribute, "write", &attribute_at)?,
            }))
        }
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(RubyExtractError::BadAttribute { at: at.to_owned() })
        }
    }
}

fn object(value: &Value, at: &str) -> Result<Object, RubyExtractError> {
    let object = value.as_object().ok_or_else(|| not_object(at))?;
    let kind = match string(object, "type", at)?.as_str() {
        "module" => Type::Module,
        "class" => Type::Class,
        "method" => Type::Method,
        "constant" => Type::Constant,
        other => {
            return Err(RubyExtractError::UnknownType {
                at: at.to_owned(),
                kind: other.to_owned(),
            });
        }
    };
    let singleton = match string(object, "scope", at)?.as_str() {
        "class" => true,
        "instance" | "" => false,
        other => {
            return Err(RubyExtractError::UnknownScope {
                at: at.to_owned(),
                scope: other.to_owned(),
            });
        }
    };
    let path = string(object, "path", at)?;
    let name = string(object, "name", at)?;
    if path.is_empty() || name.is_empty() {
        return Err(RubyExtractError::EmptyPathOrName { at: at.to_owned() });
    }
    let mut mixins = strings(object, "includes", at)?;
    mixins.extend(strings(object, "extends", at)?);
    let namespace = string(object, "namespace", at)?;
    let visibility = string(object, "visibility", at)?;
    let signature = string(object, "signature", at)?;
    let docstring = string(object, "docstring", at)?;
    let tags = tags(object, at)?;
    let file = string(object, "file", at)?;
    let generated = boolean(object, "generated", at)?;
    let line = number(object, "line", at)?;
    let owner = string(object, "owner", at)?;
    let superclass = string(object, "superclass", at)?;
    let parameters = strings(object, "parameters", at)?;
    let attribute = attribute(object, at)?;
    let value_text = string(object, "value", at)?;
    Ok(Object {
        attribute,
        docstring,
        file,
        generated,
        kind,
        line,
        mixins,
        name,
        namespace,
        owner,
        parameters,
        path,
        signature,
        singleton,
        superclass,
        tags,
        value: value_text,
        visibility,
    })
}

fn namespace_segments(path: &str) -> Vec<&str> {
    if path.is_empty() {
        Vec::new()
    } else {
        path.split("::").collect()
    }
}

fn qualified(object: &Object, name: &str) -> String {
    let mut segments: Vec<String> = namespace_segments(&object.namespace)
        .into_iter()
        .map(documentation_ir::escape_id_segment)
        .collect();
    if object.kind == Type::Method && object.singleton {
        segments.push("self".to_owned());
    }
    segments.push(documentation_ir::escape_id_segment(name));
    segments.join(".")
}

fn namespace_qualified(path: &str) -> String {
    namespace_segments(path)
        .into_iter()
        .map(documentation_ir::escape_id_segment)
        .collect::<Vec<_>>()
        .join(".")
}

fn is_hidden_itself(object: &Object) -> bool {
    object.visibility != "public"
        || object
            .tags
            .iter()
            .any(|tag| tag.kind == "private" || (tag.kind == "api" && tag.text.trim() == "private"))
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

fn parameter_name(parameter: &str) -> Option<String> {
    if parameter.starts_with('&') {
        return None;
    }
    let name = parameter
        .trim_start_matches('*')
        .trim_end_matches(':')
        .to_owned();
    if name.is_empty() { None } else { Some(name) }
}

fn draft(object: &Object) -> Option<Draft<'_>> {
    let (kind, name, signature) = match (object.kind, object.attribute.as_ref()) {
        (Type::Module, _) => (
            SymbolKind::Module,
            object.name.clone(),
            format!("module {}", object.path),
        ),
        (Type::Class, _) => {
            let signature = if object.superclass.is_empty() {
                format!("class {}", object.path)
            } else {
                format!("class {} < {}", object.path, object.superclass)
            };
            (SymbolKind::Class, object.name.clone(), signature)
        }
        (Type::Constant, _) => {
            let value = object.value.replace("\r\n", "\n");
            let first = value.lines().next().unwrap_or_default().trim_end();
            (
                SymbolKind::Constant,
                object.name.clone(),
                format!("{} = {first}", object.path),
            )
        }
        (Type::Method, Some(attribute)) => {
            let writer = object.name.ends_with('=');
            if writer && attribute.read {
                return None;
            }
            let (macro_name, name) = match (attribute.read, attribute.write) {
                (true, true) => ("attr_accessor", attribute.name.clone()),
                (true, false) => ("attr_reader", attribute.name.clone()),
                _ => ("attr_writer", format!("{}=", attribute.name)),
            };
            let signature = format!("{macro_name} :{}", attribute.name);
            (SymbolKind::Property, name, signature)
        }
        (Type::Method, None) => {
            let mut signature = object.signature.replace("\r\n", "\n");
            if object.singleton
                && !signature.starts_with("def self.")
                && let Some(rest) = signature.strip_prefix("def ")
            {
                signature = format!("def self.{rest}");
            }
            (SymbolKind::Method, object.name.clone(), signature)
        }
    };
    Some(Draft {
        kind,
        name,
        object,
        signature,
    })
}

fn params_and_incomplete(draft: &Draft<'_>, incomplete: &mut Vec<String>) -> Vec<Param> {
    let object = draft.object;
    if draft.kind != SymbolKind::Method {
        return Vec::new();
    }
    let mut params = Vec::new();
    let mut undocumented = Vec::new();
    let mut untyped = Vec::new();
    for name in object
        .parameters
        .iter()
        .filter_map(|parameter| parameter_name(parameter))
    {
        let documented = object
            .tags
            .iter()
            .find(|tag| tag.kind == "param" && tag.name == name);
        match documented {
            None => undocumented.push(name.clone()),
            Some(found) if found.types.is_empty() => untyped.push(name.clone()),
            Some(_) => {}
        }
        params.push(Param {
            name,
            r#type: documented
                .map(|found| found.types.join(", "))
                .unwrap_or_default(),
            doc: documented
                .map(|found| normalize(&found.text))
                .unwrap_or_default(),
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

fn returns_and_incomplete(draft: &Draft<'_>, incomplete: &mut Vec<String>) -> Option<Returns> {
    let object = draft.object;
    let callable = matches!(draft.kind, SymbolKind::Method | SymbolKind::Property);
    if !callable {
        return None;
    }
    let returned = object.tags.iter().find(|tag| tag.kind == "return");
    let writer_only = draft.kind == SymbolKind::Property && draft.name.ends_with('=');
    let exempt = writer_only || (object.name == "initialize" && !object.singleton);
    if !exempt && returned.is_none_or(|found| found.types.is_empty()) {
        incomplete.push("return_type".to_owned());
    }
    returned.map(|found| Returns {
        r#type: found.types.join(", "),
        doc: normalize(&found.text),
    })
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn parse_document(root: &Map<String, Value>) -> Result<(String, Vec<Object>), RubyExtractError> {
    let at = "YARD JSON";
    match number(root, "format", at)? {
        FORMAT => {}
        found => return Err(RubyExtractError::UnsupportedFormat { found }),
    }
    let config = format!(
        "ruby={};yard={};format={FORMAT}",
        string(root, "ruby", at)?,
        string(root, "yard", at)?
    );
    let objects: Vec<Object> = field(root, "objects", at)?
        .as_array()
        .ok_or_else(|| RubyExtractError::NotList {
            at: at.to_owned(),
            key: "objects",
        })?
        .iter()
        .enumerate()
        .map(|(index, value)| object(value, &format!("YARD JSON object {index}")))
        .collect::<Result<_, _>>()?;
    Ok((config, objects))
}

fn hidden_namespaces_of(objects: &[Object]) -> BTreeSet<&str> {
    objects
        .iter()
        .filter(|object| matches!(object.kind, Type::Module | Type::Class))
        .filter(|object| is_hidden_itself(object))
        .map(|object| object.path.as_str())
        .collect()
}

fn is_hidden(object: &Object, hidden_namespaces: &BTreeSet<&str>) -> bool {
    if is_hidden_itself(object) {
        return true;
    }
    let mut namespace = object.namespace.as_str();
    while !namespace.is_empty() {
        if hidden_namespaces.contains(namespace) {
            return true;
        }
        namespace = namespace.rsplit_once("::").map_or("", |(parent, _)| parent);
    }
    false
}

/// Converts YARD JSON into a documentation shard.
///
/// # Errors
///
/// Returns an error when the JSON is malformed or lists no public API.
#[inline]
pub fn convert(json: &str, package: &str) -> Result<DocIr, RubyExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(RubyExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let root: Value = serde_json::from_str(json).map_err(RubyExtractError::Malformed)?;
    let document = root.as_object().ok_or_else(|| not_object("YARD JSON"))?;
    let (config, objects) = parse_document(document)?;

    let mut owners: BTreeMap<&str, &str> = BTreeMap::new();
    for object in &objects {
        if matches!(object.kind, Type::Module | Type::Class) {
            let _prev = owners.insert(object.path.as_str(), object.owner.as_str());
        }
    }
    let namespace_id = |path: &str| -> Option<String> {
        let owner = owners.get(path)?;
        let owning = if owner.is_empty() { package } else { owner };
        Some(format!("{LANGUAGE}:{owning}:{}", namespace_qualified(path)))
    };
    let hidden_namespaces = hidden_namespaces_of(&objects);
    let hidden = |object: &Object| is_hidden(object, &hidden_namespaces);

    let prefix = format!("{LANGUAGE}:{package}:");
    let mut symbols = Vec::new();
    for object in objects
        .iter()
        .filter(|candidate| candidate.owner.is_empty() && !hidden(candidate))
    {
        let Some(draft) = draft(object) else {
            continue;
        };
        let mut incomplete = Vec::new();
        let doc = normalize(&object.docstring);
        if doc.is_empty() {
            incomplete.push("doc".to_owned());
        }
        let params = params_and_incomplete(&draft, &mut incomplete);
        let returns = returns_and_incomplete(&draft, &mut incomplete);
        let member_of: Vec<String> = namespace_id(&object.namespace).into_iter().collect();
        let mut implements: Vec<String> = object
            .mixins
            .iter()
            .filter_map(|path| namespace_id(path))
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
        let mut extensions = vec![extension(KEY_CONFIG, &config)];
        if !incomplete.is_empty() {
            extensions.push(extension(KEY_INCOMPLETE, &incomplete.join(";")));
        }
        symbols.push(Symbol {
            id: format!("{prefix}{}", qualified(object, &draft.name)),
            kind: i32::from(draft.kind),
            signature_text: draft.signature,
            doc_markdown: doc,
            params,
            returns,
            source: Some(SourceRef {
                file: object.file.clone(),
                line: object.line,
                generated: object.generated,
            }),
            visibility: i32::from(Visibility::Public),
            relations,
            extensions,
            display_name: object.path.clone(),
            ..Symbol::default()
        });
    }
    if symbols.is_empty() {
        return Err(RubyExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(RubyExtractError::InvalidIr)?;
    Ok(shard)
}
