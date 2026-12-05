//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use core::error;
use core::fmt;
use documentation_ir::tool;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use documentation_ir::proto::{DocIr, Extension, Relations, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use serde_json::Value;

mod html;

use html::{Node, markdown, text};

const LANGUAGE: &str = "ocaml";
const PAGE_FILE: &str = "index.html.json";
const KEY_INCOMPLETE: &str = "ocaml.incomplete";
const KEY_CONFIG: &str = "ocaml.config";
const KEY_ITEM: &str = "ocaml.item";

/// The `OcamlExtractError` enum.
#[derive(Debug)]
pub enum OcamlExtractError {
    /// The `InvalidIr` variant.
    InvalidIr(documentation_ir::Error),
    /// The `InvalidPackage` variant.
    InvalidPackage {
        /// The `package` field.
        package: String,
    },
    /// The `Io` variant.
    Io(PathIoError),
    /// The `Malformed` variant.
    Malformed {
        /// The `key` field.
        key: String,
        /// The `source` field.
        source: serde_json::Error,
    },
    /// The `NoPublicApi` variant.
    NoPublicApi {
        /// The `package` field.
        package: String,
    },
    /// The `NotBelowPackage` variant.
    NotBelowPackage {
        /// The `key` field.
        key: String,
    },
    /// The `Stat` variant.
    Stat {
        /// The `path` field.
        path: PathBuf,
        /// The `source` field.
        source: io::Error,
    },
    /// The `Write` variant.
    Write(WriteShardError),
}

impl fmt::Display for OcamlExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Io(ref error) => error.fmt(f),
            Self::Stat {
                ref path,
                ref source,
            } => write!(f, "cannot stat {}: {source}", path.display()),
            Self::InvalidPackage { ref package } => write!(f, "invalid package '{package}'"),
            Self::Malformed {
                ref key,
                ref source,
            } => {
                write!(f, "odoc page '{key}' is malformed: {source}")
            }
            Self::NotBelowPackage { ref key } => {
                write!(f, "odoc page '{key}' is not below a package directory")
            }
            Self::NoPublicApi { ref package } => write!(
                f,
                "odoc output lists no public OCaml API of package '{package}'"
            ),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl error::Error for OcamlExtractError {
    #[inline]
    fn cause(&self) -> Option<&dyn error::Error> {
        self.source()
    }

    #[inline]
    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    #[inline]
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::Stat { ref source, .. } => Some(source),
            Self::Malformed { ref source, .. } => Some(source),
            Self::Write(ref error) => Some(error),
            Self::InvalidPackage { .. }
            | Self::NotBelowPackage { .. }
            | Self::NoPublicApi { .. }
            | Self::InvalidIr(_) => None,
        }
    }
}

/// The `Options` struct.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The `config` field.
    pub config: String,
    /// The `html` field.
    pub html: Vec<String>,
    /// The `out` field.
    pub out: String,
    /// The `package` field.
    pub package: String,
}

/// The `run_process` function.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("ocaml_extract", usage(), parse_args, run, args)
}

/// The `usage` function.
#[must_use]
#[inline]
pub fn usage() -> &'static str {
    "usage: ocaml_extract --html DIR... --package NAME [--config TEXT] --out FILE"
}

/// The `parse_args` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn parse_args(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--html", "--package", "--config", "--out"])?;
    let package = flags.one("--package")?;
    let config = flags.optional("--config")?.unwrap_or_default();
    let out = flags.one("--out")?;
    let html = flags.many("--html");
    if html.is_empty() {
        return Err(FlagError::Required {
            flag: "--html".to_owned(),
        });
    }
    Ok(Options {
        config,
        html,
        out,
        package,
    })
}

/// The `run` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn run(options: &Options) -> Result<(), OcamlExtractError> {
    let mut pages = Vec::new();
    for html in &options.html {
        collect(Path::new(html), Path::new(""), &mut pages)?;
    }
    pages.sort_by(|left_value, second| left_value.0.cmp(&second.0));
    let shard = convert(&pages, &options.package, &options.config)?;
    tool::write_shard(&options.out, &shard).map_err(OcamlExtractError::Write)
}

fn collect(
    root: &Path,
    relative: &Path,
    pages: &mut Vec<(String, String)>,
) -> Result<(), OcamlExtractError> {
    let directory: PathBuf = root.join(relative);
    for entry in path_io::read_dir(&directory).map_err(OcamlExtractError::Io)? {
        let Some(file_name) = entry.file_name() else {
            continue;
        };
        let name = file_name.to_string_lossy().into_owned();
        let path = relative.join(&name);
        let kind = fs::symlink_metadata(&entry)
            .map_err(|source| OcamlExtractError::Stat {
                path: entry.clone(),
                source,
            })?
            .file_type();
        if kind.is_dir() {
            collect(root, &path, pages)?;
        } else if name == PAGE_FILE {
            let json = path_io::read_to_string(&entry).map_err(OcamlExtractError::Io)?;
            let key = relative
                .components()
                .map(|ch| ch.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            pages.push((key, json));
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct Item {
    doc: String,
    kind: SymbolKind,
    label: &'static str,
    name: String,
    parent: Option<String>,
    path: String,
    signature: String,
}

fn split_anchor(id: &str) -> Option<(&'static str, &str)> {
    const LABELS: [&str; 9] = [
        "module-type",
        "class-type",
        "module",
        "class",
        "exception",
        "extension",
        "method",
        "type",
        "val",
    ];
    for label in LABELS {
        if let Some(name) = id
            .strip_prefix(label)
            .and_then(|reader| reader.strip_prefix('-'))
            && !name.is_empty()
        {
            return Some((label, name));
        }
    }
    None
}

fn kind_of(label: &str) -> SymbolKind {
    match label {
        "module" => SymbolKind::Module,
        "module-type" | "class-type" => SymbolKind::Interface,
        "class" => SymbolKind::Class,
        "method" => SymbolKind::Method,
        "val" => SymbolKind::Function,
        "exception" | "extension" => SymbolKind::EnumVariant,
        _ => SymbolKind::TypeAlias,
    }
}

fn keyword(label: &str) -> &'static str {
    match label {
        "module" => "module",
        "module-type" => "module type",
        "class" => "class",
        "class-type" => "class type",
        _ => "",
    }
}

fn page_names(key: &str) -> Result<(Vec<String>, &'static str), OcamlExtractError> {
    let mut segments: Vec<&str> = key
        .split('/')
        .filter(|text_value| !text_value.is_empty())
        .collect();
    if segments.len() < 2 {
        return Err(OcamlExtractError::NotBelowPackage {
            key: key.to_owned(),
        });
    }
    let _unused1 = segments.remove(0);
    let mut names = Vec::new();
    let mut label = "module";
    for segment in segments {
        if let Some((found, name)) = split_anchor(segment) {
            label = found;
            names.push(name.to_owned());
        } else {
            label = "module";
            names.push(segment.to_owned());
        }
    }
    Ok((names, label))
}

fn walk<'input>(node: &'input Node, found: &mut Vec<&'input Node>) {
    if node.has_class("odoc-spec") {
        found.push(node);
    }
    for child in node.children() {
        walk(child, found);
    }
}

fn items_of(content: &Node, parent: &str) -> Vec<Item> {
    let mut specs = Vec::new();
    walk(content, &mut specs);
    let mut items = Vec::new();
    for spec in specs {
        let Some(head) = spec
            .children()
            .iter()
            .find(|ch| ch.has_class("spec") && ch.has_class("anchored"))
        else {
            continue;
        };
        let Some((label, name)) = head.attr("id").and_then(split_anchor) else {
            continue;
        };
        let doc = spec
            .children()
            .iter()
            .find(|ch| ch.has_class("spec-doc"))
            .map(markdown)
            .unwrap_or_default();
        items.push(Item {
            doc,
            kind: kind_of(label),
            label,
            name: name.to_owned(),
            parent: Some(parent.to_owned()),
            path: format!("{parent}.{name}"),
            signature: text(head, &["def-doc", "anchor"]),
        });
    }
    items
}

fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

fn qualified(path: &str) -> String {
    path.split('.')
        .filter(|segment| !segment.is_empty())
        .map(documentation_ir::escape_id_segment)
        .collect::<Vec<_>>()
        .join(".")
}

/// The `convert` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn convert(
    pages: &[(String, String)],
    package: &str,
    config: &str,
) -> Result<DocIr, OcamlExtractError> {
    if package.is_empty() || package.contains(':') || package.chars().any(char::is_whitespace) {
        return Err(OcamlExtractError::InvalidPackage {
            package: package.to_owned(),
        });
    }
    let items = items_from_pages(pages)?;
    let mut symbols = symbols_of(&items, package, config);
    if symbols.is_empty() {
        return Err(OcamlExtractError::NoPublicApi {
            package: package.to_owned(),
        });
    }
    symbols.sort_by(|left_value, second| left_value.id.cmp(&second.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(OcamlExtractError::InvalidIr)?;
    Ok(shard)
}

fn items_from_pages(pages: &[(String, String)]) -> Result<Vec<Item>, OcamlExtractError> {
    let mut items: Vec<Item> = Vec::new();
    for &(ref key, ref json) in pages {
        let root: Value =
            serde_json::from_str(json).map_err(|source| OcamlExtractError::Malformed {
                key: key.clone(),
                source,
            })?;
        let field = |name: &str| -> String {
            root.get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let (names, label) = page_names(key)?;
        let path = names.join(".");
        let parent = match names.split_last() {
            Some((_, init)) if !init.is_empty() => Some(init.join(".")),
            _ => None,
        };
        let name = names.last().cloned().unwrap_or_default();
        let preamble = html::parse(&field("preamble"));
        items.push(Item {
            doc: markdown(&Node::root(preamble)),
            kind: kind_of(label),
            label,
            name: name.clone(),
            parent,
            path: path.clone(),
            signature: format!("{} {name}", keyword(label)),
        });
        let content = Node::root(html::parse(&field("content")));
        items.extend(items_of(&content, &path));
    }
    items.sort_by(|left_value, second| {
        (&left_value.path, left_value.label).cmp(&(&second.path, second.label))
    });
    Ok(items)
}

fn symbols_of(items: &[Item], package: &str, config: &str) -> Vec<Symbol> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        *seen.entry(item.path.clone()).or_default() += 1;
    }
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    let prefix = format!("{LANGUAGE}:{package}:");
    let mut symbols = Vec::new();
    for item in items {
        let first = used.entry(item.path.clone()).or_default();
        let ambiguous = seen.get(&item.path).copied().unwrap_or(0) > 1;
        let path = if ambiguous && *first > 0 {
            format!("{}-{}", item.path, item.label)
        } else {
            item.path.clone()
        };
        *first += 1;
        let relations = item.parent.as_ref().map(|parent| Relations {
            member_of: vec![format!("{prefix}{}", qualified(parent))],
            implements: Vec::new(),
            reexported_as: Vec::new(),
        });
        let doc = item.doc.trim().to_owned();
        let mut extensions = vec![extension(KEY_ITEM, item.label)];
        if doc.is_empty() {
            extensions.push(extension(KEY_INCOMPLETE, "doc"));
        }
        if !config.is_empty() {
            extensions.push(extension(KEY_CONFIG, config));
        }
        extensions.sort_by(|left_value, second| left_value.key.cmp(&second.key));
        let signature = if item.signature.trim().is_empty() {
            item.name.clone()
        } else {
            item.signature.clone()
        };
        symbols.push(Symbol {
            id: format!("{prefix}{}", qualified(&path)),
            kind: i32::from(item.kind),
            signature_text: signature,
            doc_markdown: doc,
            visibility: i32::from(Visibility::Public),
            relations,
            extensions,
            display_name: item.name.clone(),
            ..Symbol::default()
        });
    }
    symbols
}

#[cfg(test)]
mod lib_tests;
