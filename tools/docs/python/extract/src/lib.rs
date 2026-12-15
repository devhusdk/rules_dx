extern crate alloc;

#[cfg(test)]
mod lib_tests;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::{self, Write as _};
use std::path::Path;

use documentation_ir::proto::{
    DocIr, Extension, Param, Relations, Returns, SourceRef, Symbol, SymbolKind, Visibility,
};
use documentation_ir::tool::{self, FlagError, PathIoError, SourcesError, WriteShardError, path_io};
use serde_json::Value;

const LANGUAGE: &str = "python";
const FORMAT: u64 = 1;
const KEY_CONFIG: &str = "python.config";
const KEY_INCOMPLETE: &str = "python.incomplete";
const ROOT_SEGMENT: &str = "__init__";

type SourceMap<'map> = &'map dyn Fn(&str) -> Result<(String, bool), PythonExtractError>;

#[derive(Debug)]
enum PythonExtractError {
    ForeignModule { module: String, package: String },
    ForeignPackage { found: String, package: String },
    InvalidIr(documentation_ir::Error),
    InvalidPackage { package: String },
    Io(PathIoError),
    Malformed(serde_json::Error),
    MissingHeader { key: String },
    NoModule,
    NoPublicApi { package: String },
    Sources(SourcesError),
    UnmappedSource { staged: String },
    UnsupportedFormat { found: Option<Value> },
    Write(WriteShardError),
}

impl fmt::Display for PythonExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ForeignModule {
                ref module,
                ref package,
            } => write!(f, "griffe JSON module '{module}' is not package '{package}'"),
            Self::ForeignPackage {
                ref found,
                ref package,
            } => write!(
                f,
                "griffe JSON describes package '{found}', expected '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Io(ref error) => error.fmt(f),
            Self::Malformed(ref error) => write!(f, "griffe JSON is malformed: {error}"),
            Self::MissingHeader { ref key } => write!(f, "griffe JSON has no '{key}'"),
            Self::NoModule => f.write_str("griffe JSON has no module"),
            Self::NoPublicApi { ref package } => write!(
                f,
                "griffe JSON lists no public Python API of package '{package}'"
            ),
            Self::Sources(ref error) => error.fmt(f),
            Self::UnmappedSource { ref staged } => {
                write!(f, "source '{staged}' is not in the srcs manifest")
            }
            Self::UnsupportedFormat { ref found } => write!(
                f,
                "griffe JSON format {found:?} is not supported, expected {FORMAT}"
            ),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl core::error::Error for PythonExtractError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::Malformed(ref error) => Some(error),
            Self::Sources(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::ForeignModule { .. }
            | Self::ForeignPackage { .. }
            | Self::InvalidIr(_)
            | Self::InvalidPackage { .. }
            | Self::MissingHeader { .. }
            | Self::NoModule
            | Self::NoPublicApi { .. }
            | Self::UnmappedSource { .. }
            | Self::UnsupportedFormat { .. } => None,
        }
    }
}

struct Draft {
    incomplete: Vec<String>,
    kind: SymbolKind,
    params: Vec<Param>,
    returns: Option<Returns>,
    signature: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    json: String,
    out: String,
    package: String,
    root: String,
    srcs: String,
}

#[derive(Default)]
struct Reach<'val> {
    def: Option<&'val Value>,
    paths: BTreeMap<String, String>,
}

struct Walker<'val> {
    defs: BTreeMap<String, &'val Value>,
    pending: BTreeMap<String, BTreeMap<String, String>>,
    reached: BTreeMap<String, Reach<'val>>,
    walked: BTreeSet<String>,
}

impl<'val> Walker<'val> {
    fn record(&mut self, def: &'val Value, path: String, parent: &str) {
        let key = text(def, "path").to_owned();
        let reach = self.reached.entry(key).or_default();
        reach.def = Some(def);
        drop(reach.paths.insert(path, parent.to_owned()));
    }

    fn walk(&mut self, container: &'val Value, container_path: &str) {
        for (name, member) in members(container) {
            if !is_public(container, name, member) {
                continue;
            }
            let path = format!("{container_path}.{name}");
            if kind_of(member) == "alias" {
                let Some(target) = self.defs.get(text(member, "target_path")).copied() else {
                    continue;
                };
                if is_container(target) {
                    drop(
                        self.pending
                            .entry(text(target, "path").to_owned())
                            .or_default()
                            .insert(path.clone(), container_path.to_owned()),
                    );
                }
                self.record(target, path, container_path);
                continue;
            }
            self.record(member, path.clone(), container_path);
            if is_container(member) && self.walked.insert(text(member, "path").to_owned()) {
                self.walk(member, &path);
            }
        }
    }
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("python_extract", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: python_extract --json FILE --package NAME --root DIR --srcs FILE --out FILE"
}

fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--json", "--package", "--root", "--srcs", "--out"])?;
    let json = flags.one("--json")?;
    let package = flags.one("--package")?;
    let root = flags.one("--root")?;
    let srcs = flags.one("--srcs")?;
    let out = flags.one("--out")?;
    Ok(Options {
        json,
        out,
        package,
        root,
        srcs,
    })
}

fn run(options: &Options) -> Result<(), PythonExtractError> {
    let json =
        path_io::read_to_string(Path::new(&options.json)).map_err(PythonExtractError::Io)?;
    let manifest =
        path_io::read_to_string(Path::new(&options.srcs)).map_err(PythonExtractError::Io)?;
    let sources = source_map(&manifest).map_err(PythonExtractError::Sources)?;
    let root = options.root.trim_end_matches('/');
    let shard = convert_mapped(&json, &options.package, &|file| {
        let staged = staged_path(root, file);
        sources
            .get(&staged)
            .cloned()
            .ok_or(PythonExtractError::UnmappedSource { staged })
    })?;
    tool::write_shard(&options.out, &shard).map_err(PythonExtractError::Write)
}

fn staged_path(root: &str, file: &str) -> String {
    format!("{root}/{}", file.replace('\\', "/"))
}

fn source_map(manifest: &str) -> Result<BTreeMap<String, (String, bool)>, SourcesError> {
    Ok(tool::parse_sources(manifest)?
        .into_iter()
        .map(|source| (source.exec_path, (source.rel, source.generated)))
        .collect())
}

fn escape_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            out.push(char::from(byte));
        } else {
            write!(out, "~{byte:02X}").unwrap_or_default();
        }
    }
    out
}

fn text<'val>(object: &'val Value, key: &str) -> &'val str {
    object.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn list<'val>(object: &'val Value, key: &str) -> &'val [Value] {
    object
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn members(object: &Value) -> BTreeMap<&str, &Value> {
    object
        .get("members")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.as_str(), value))
                .collect()
        })
        .unwrap_or_default()
}

fn kind_of(object: &Value) -> &str {
    text(object, "kind")
}

fn is_container(object: &Value) -> bool {
    matches!(kind_of(object), "module" | "class")
}

fn has_label(object: &Value, label: &str) -> bool {
    list(object, "labels")
        .iter()
        .any(|value| value.as_str() == Some(label))
}

fn exports(object: &Value) -> Option<BTreeSet<&str>> {
    let entries = object.get("exports")?.as_array()?;
    Some(entries.iter().filter_map(Value::as_str).collect())
}

fn is_public(container: &Value, name: &str, member: &Value) -> bool {
    let alias = kind_of(member) == "alias";
    if kind_of(member) == "module" && !alias {
        return !name.starts_with('_');
    }
    if kind_of(container) == "module"
        && let Some(names) = exports(container)
    {
        return names.contains(name);
    }
    if alias || name.starts_with('_') {
        return false;
    }
    let instance_only = has_label(member, "instance-attribute")
        && !has_label(member, "class-attribute")
        && !has_label(member, "module-attribute")
        && member.get("docstring").is_none();
    !instance_only
}

fn is_enum(object: &Value) -> bool {
    list(object, "bases").iter().any(|entry| {
        let base = entry.as_str().unwrap_or_default();
        let last = base.rsplit('.').next().unwrap_or_default();
        matches!(last, "Enum" | "IntEnum" | "StrEnum" | "Flag" | "IntFlag")
    })
}

fn index<'val>(object: &'val Value, defs: &mut BTreeMap<String, &'val Value>) {
    if kind_of(object) == "alias" {
        return;
    }
    let _previous = defs.insert(text(object, "path").to_owned(), object);
    for member in members(object).into_values() {
        index(member, defs);
    }
}

fn render_parameters(parameters: &[Value], in_class: bool) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut keyword_marker_needed = true;
    let mut after_positional_only = false;
    let mut shown: Vec<&Value> = parameters.iter().collect();
    if in_class
        && matches!(
            shown.first().map(|param| text(param, "name")),
            Some("self" | "cls")
        )
    {
        let _removed = shown.remove(0);
    }
    for (index, parameter) in shown.iter().enumerate() {
        let kind = text(parameter, "kind");
        if after_positional_only && kind != "positional-only" {
            out.push("/".to_owned());
            after_positional_only = false;
        }
        if keyword_marker_needed && kind == "keyword-only" {
            out.push("*".to_owned());
            keyword_marker_needed = false;
        }
        let prefix = match kind {
            "variadic positional" => "*",
            "variadic keyword" => "**",
            _ => "",
        };
        keyword_marker_needed = match kind {
            "variadic positional" => false,
            "positional or keyword" | "positional-only" => true,
            _ => keyword_marker_needed,
        };
        if kind == "positional-only" {
            after_positional_only = true;
        }
        let mut rendered = format!("{prefix}{}", text(parameter, "name"));
        let annotation = text(parameter, "annotation");
        let default = text(parameter, "default");
        if !annotation.is_empty() {
            write!(rendered, ": {annotation}").unwrap_or_default();
        }
        if !default.is_empty() && !prefix.starts_with('*') {
            let spacing = if annotation.is_empty() { "=" } else { " = " };
            write!(rendered, "{spacing}{default}").unwrap_or_default();
        }
        out.push(rendered);
        if index.saturating_add(1) == shown.len() && after_positional_only {
            out.push("/".to_owned());
        }
    }
    out.join(", ")
}

fn normalize(value: &str) -> String {
    value.replace("\r\n", "\n").trim_end().to_owned()
}

fn sections<'val>(object: &'val Value, kind: &str) -> Vec<&'val Value> {
    let parsed = object
        .get("docstring")
        .map(|doc| list(doc, "parsed"))
        .unwrap_or_default();
    parsed
        .iter()
        .filter(|section| text(section, "kind") == kind)
        .collect()
}

fn description(object: &Value) -> String {
    let paragraphs: Vec<String> = sections(object, "text")
        .iter()
        .map(|section| normalize(text(section, "value")))
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    paragraphs.join("\n\n")
}

fn examples(object: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for section in sections(object, "examples") {
        for entry in list(section, "value") {
            let code = entry
                .as_array()
                .and_then(|pair| pair.get(1))
                .and_then(Value::as_str)
                .map(normalize)
                .unwrap_or_default();
            if !code.is_empty() {
                out.push(code);
            }
        }
    }
    out
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn join_id(package: &str, path: &str) -> String {
    let prefix = format!("{package}.");
    let rest = path.strip_prefix(&prefix).unwrap_or("");
    let qualified = if rest.is_empty() {
        ROOT_SEGMENT.to_owned()
    } else {
        rest.split('.')
            .map(escape_segment)
            .collect::<Vec<_>>()
            .join(".")
    };
    format!("{LANGUAGE}:{package}:{qualified}")
}

fn returns_of<'val>(
    def: &'val Value,
    incomplete: &mut Vec<String>,
) -> (Option<Returns>, &'val str) {
    let annotation = def
        .get("returns")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let notes: Vec<String> = sections(def, "returns")
        .iter()
        .flat_map(|section| list(section, "value"))
        .map(|entry| normalize(text(entry, "description")))
        .filter(|note| !note.is_empty())
        .collect();
    let section_type = sections(def, "returns")
        .iter()
        .flat_map(|section| list(section, "value"))
        .map(|entry| text(entry, "annotation"))
        .find(|kind| !kind.is_empty())
        .unwrap_or_default();
    if annotation.is_empty() && section_type.is_empty() {
        incomplete.push("return_type".to_owned());
    }
    let returns = if annotation.is_empty() && notes.is_empty() && section_type.is_empty() {
        None
    } else {
        let kind = if annotation.is_empty() {
            section_type
        } else {
            annotation
        };
        Some(Returns {
            r#type: kind.to_owned(),
            doc: notes.join("\n"),
        })
    };
    (returns, annotation)
}

fn function_draft(def: &Value, docs: &Value, in_class: bool, name: &str) -> Draft {
    let parameters = list(def, "parameters");
    let doc_sections = sections(docs, "parameters");
    let documented: Vec<&Value> = doc_sections
        .iter()
        .flat_map(|section| list(section, "value"))
        .collect();
    let mut undocumented = Vec::new();
    let mut untyped = Vec::new();
    let mut params = Vec::new();
    let skip = usize::from(
        in_class
            && matches!(
                parameters.first().map(|param| text(param, "name")),
                Some("self" | "cls")
            ),
    );
    for parameter in parameters.iter().skip(skip) {
        let raw = text(parameter, "name");
        let prefix = match text(parameter, "kind") {
            "variadic positional" => "*",
            "variadic keyword" => "**",
            _ => "",
        };
        let note = documented.iter().find(|entry| text(entry, "name") == raw);
        let doc = note.map(|entry| normalize(text(entry, "description")));
        let signature_type = text(parameter, "annotation");
        let documented_type = note.map_or("", |entry| text(entry, "annotation"));
        let annotation = if signature_type.is_empty() {
            documented_type
        } else {
            signature_type
        };
        if doc.as_deref().unwrap_or_default().is_empty() {
            undocumented.push(raw.to_owned());
        }
        if annotation.is_empty() {
            untyped.push(raw.to_owned());
        }
        params.push(Param {
            name: format!("{prefix}{raw}"),
            r#type: annotation.to_owned(),
            doc: doc.unwrap_or_default(),
        });
    }
    let mut incomplete = Vec::new();
    if !undocumented.is_empty() {
        incomplete.push(format!("params={}", undocumented.join(",")));
    }
    if !untyped.is_empty() {
        incomplete.push(format!("param_types={}", untyped.join(",")));
    }
    let (returns, annotation) = returns_of(def, &mut incomplete);
    let asynchronous = if has_label(def, "async") {
        "async "
    } else {
        ""
    };
    let rendered = render_parameters(parameters, in_class);
    let tail = if annotation.is_empty() {
        String::new()
    } else {
        format!(" -> {annotation}")
    };
    Draft {
        kind: if in_class {
            SymbolKind::Method
        } else {
            SymbolKind::Function
        },
        signature: format!("{asynchronous}def {name}({rendered}){tail}"),
        params,
        returns,
        incomplete,
    }
}

fn value_suffix(def: &Value) -> String {
    let value = text(def, "value");
    if value.is_empty() {
        String::new()
    } else {
        format!(" = {}", value.lines().next().unwrap_or_default())
    }
}

fn draft(def: &Value, parent: Option<&Value>) -> Draft {
    let name = text(def, "name");
    let in_class = parent.is_some_and(|node| kind_of(node) == "class");
    let plain = |kind, signature: String| Draft {
        kind,
        signature,
        params: Vec::new(),
        returns: None,
        incomplete: Vec::new(),
    };
    let annotation = text(def, "annotation");
    let annotated = if annotation.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {annotation}")
    };
    match kind_of(def) {
        "module" => plain(SymbolKind::Module, format!("module {}", text(def, "path"))),
        "class" => {
            let bases: Vec<&str> = list(def, "bases")
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let tail = if bases.is_empty() {
                String::new()
            } else {
                format!("({})", bases.join(", "))
            };
            let mut out = plain(
                if is_enum(def) {
                    SymbolKind::Enum
                } else {
                    SymbolKind::Class
                },
                format!("class {name}{tail}"),
            );
            if let Some(init) = members(def).get("__init__") {
                let function = function_draft(init, def, true, name);
                out.params = function.params;
                out.incomplete = function
                    .incomplete
                    .into_iter()
                    .filter(|reason| reason != "return_type")
                    .collect();
            }
            out
        }
        "function" => function_draft(def, def, in_class, name),
        "type alias" => plain(
            SymbolKind::TypeAlias,
            format!("type {name}{}", value_suffix(def)),
        ),
        _ if has_label(def, "property") => {
            let mut out = plain(SymbolKind::Property, annotated);
            if annotation.is_empty() {
                out.incomplete.push("return_type".to_owned());
            }
            out
        }
        _ if in_class && parent.is_some_and(is_enum) => plain(
            SymbolKind::EnumVariant,
            format!("{name}{}", value_suffix(def)),
        ),
        _ if in_class => plain(
            SymbolKind::Field,
            format!("{annotated}{}", value_suffix(def)),
        ),
        _ => plain(
            SymbolKind::Constant,
            format!("{annotated}{}", value_suffix(def)),
        ),
    }
}

#[cfg(test)]
fn convert(json: &str, package: &str) -> Result<DocIr, PythonExtractError> {
    convert_mapped(json, package, &|file| Ok((file.to_owned(), false)))
}

fn shard_config(root: &Value, package: &str) -> Result<String, PythonExtractError> {
    let header = |key: &str| -> Result<&str, PythonExtractError> {
        root.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| PythonExtractError::MissingHeader {
                key: key.to_owned(),
            })
    };
    let found = header("package")?;
    if found != package {
        return Err(PythonExtractError::ForeignPackage {
            found: found.to_owned(),
            package: package.to_owned(),
        });
    }
    Ok(format!(
        "docstyle={};format={FORMAT};griffe={};python={}",
        header("docstyle")?,
        header("griffe")?,
        header("python")?
    ))
}

fn walk_module<'val>(module: &'val Value, package: &str) -> Walker<'val> {
    let mut defs = BTreeMap::new();
    index(module, &mut defs);
    let mut walker = Walker {
        defs,
        pending: BTreeMap::new(),
        reached: BTreeMap::new(),
        walked: BTreeSet::new(),
    };
    walker.record(module, package.to_owned(), "");
    let _first: bool = walker.walked.insert(package.to_owned());
    walker.walk(module, package);
    loop {
        let next = walker
            .pending
            .iter()
            .find(|&(def, _)| !walker.walked.contains(def))
            .map(|(def, paths)| (def.clone(), paths.keys().next().cloned()));
        let Some((def, Some(path))) = next else {
            break;
        };
        let _fresh: bool = walker.walked.insert(def.clone());
        if let Some(container) = walker.defs.get(&def).copied() {
            walker.walk(container, &path);
        }
    }
    walker
}

fn canonical_path(def: &str, reach: &Reach<'_>) -> Option<String> {
    if reach.paths.contains_key(def) {
        Some(def.to_owned())
    } else {
        reach.paths.keys().next().cloned()
    }
}

fn reached_symbol(
    def_path: &str,
    reach: &Reach<'_>,
    by_path: &BTreeMap<&str, &Value>,
    package: &str,
    config: &str,
    map: SourceMap<'_>,
) -> Result<Option<Symbol>, PythonExtractError> {
    let (Some(def), Some(path)) = (reach.def, canonical_path(def_path, reach)) else {
        return Ok(None);
    };
    let parent_path = reach.paths.get(&path).map_or("", String::as_str);
    let parent_def = by_path.get(parent_path).copied();
    let draft = draft(def, parent_def);
    let mut incomplete = Vec::new();
    let doc = description(def);
    if doc.is_empty() {
        incomplete.push("doc".to_owned());
    }
    incomplete.extend(draft.incomplete);
    let member_of: Vec<String> = if parent_path.is_empty() {
        Vec::new()
    } else {
        vec![join_id(package, parent_path)]
    };
    let reexported_as: Vec<String> = reach
        .paths
        .keys()
        .filter(|other| **other != path)
        .map(|other| join_id(package, other))
        .collect();
    let relations = if member_of.is_empty() && reexported_as.is_empty() {
        None
    } else {
        Some(Relations {
            member_of,
            implements: Vec::new(),
            reexported_as,
        })
    };
    let mut extensions = vec![extension(KEY_CONFIG, config)];
    if !incomplete.is_empty() {
        extensions.push(extension(KEY_INCOMPLETE, &incomplete.join(";")));
    }
    let file = text(def, "relative_package_filepath");
    let mapped = if file.is_empty() {
        None
    } else {
        Some(map(file)?)
    };
    Ok(Some(Symbol {
        id: join_id(package, &path),
        kind: i32::from(draft.kind),
        signature_text: draft.signature,
        doc_markdown: doc,
        params: draft.params,
        returns: draft.returns,
        examples: examples(def),
        source: mapped.map(|(mapped_file, generated)| SourceRef {
            file: mapped_file,
            line: def.get("lineno").and_then(Value::as_u64).unwrap_or(0),
            generated,
        }),
        visibility: i32::from(Visibility::Public),
        relations,
        extensions,
        display_name: path,
    }))
}

fn convert_mapped(
    json: &str,
    package: &str,
    map: SourceMap<'_>,
) -> Result<DocIr, PythonExtractError> {
    if package.is_empty()
        || package.contains([':', '.'])
        || package.chars().any(char::is_whitespace)
    {
        return Err(PythonExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let root: Value = serde_json::from_str(json).map_err(PythonExtractError::Malformed)?;
    if root.get("format").and_then(Value::as_u64) != Some(FORMAT) {
        return Err(PythonExtractError::UnsupportedFormat {
            found: root.get("format").cloned(),
        });
    }
    let config = shard_config(&root, package)?;
    let module = root
        .get("module")
        .filter(|module| kind_of(module) == "module")
        .ok_or(PythonExtractError::NoModule)?;
    let module_path = text(module, "path");
    if module_path != package {
        return Err(PythonExtractError::ForeignModule {
            module: module_path.to_owned(),
            package: package.to_owned(),
        });
    }

    let walker = walk_module(module, package);
    let by_path: BTreeMap<&str, &Value> = walker
        .reached
        .values()
        .filter_map(|reach| reach.def.map(|def| (reach, def)))
        .flat_map(|(reach, def)| reach.paths.keys().map(move |path| (path.as_str(), def)))
        .collect();
    let mut symbols = Vec::new();
    for (def_path, reach) in &walker.reached {
        if let Some(symbol) = reached_symbol(def_path, reach, &by_path, package, &config, map)? {
            symbols.push(symbol);
        }
    }
    if symbols.len() < 2 {
        return Err(PythonExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(PythonExtractError::InvalidIr)?;
    Ok(shard)
}
