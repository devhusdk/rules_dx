//! Hoogle text to documentation IR shard converter for Haskell.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;
use core::error::Error;
use core::fmt::{self, Write as _};
use core::mem;
use documentation_ir::proto::{DocIr, Extension, SourceRef, Symbol, SymbolKind, Visibility};
use documentation_ir::tool::{
    self, FlagError, PathIoError, Source, SourcesError, WriteShardError, parse_sources, path_io,
};
use std::path::Path;

const LANGUAGE: &str = "haskell";
const KEY_CONFIG: &str = "haskell.config";

#[derive(Debug)]
enum HaskellExtractError {
    InvalidIr(documentation_ir::Error),
    ModuleNotInManifest { module: String },
    NoHoogleFile { dir: String },
    Read(PathIoError),
    SeveralHoogleFiles { dir: String },
    Sources(SourcesError),
    Write(WriteShardError),
}

impl fmt::Display for HaskellExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::NoHoogleFile { ref dir } => write!(f, "no *.txt Hoogle file in {dir}"),
            Self::SeveralHoogleFiles { ref dir } => write!(f, "several *.txt files in {dir}"),
            Self::Sources(ref error) => error.fmt(f),
            Self::ModuleNotInManifest { ref module } => {
                write!(f, "module '{module}' is not in the srcs manifest")
            }
            Self::InvalidIr(ref error) => {
                f.write_str("invalid IR: ")?;
                fmt::Debug::fmt(error, f)
            }
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for HaskellExtractError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        if let Self::Read(ref error) = *self {
            return Some(error);
        }
        if let Self::Sources(ref error) = *self {
            return Some(error);
        }
        if let Self::Write(ref error) = *self {
            return Some(error);
        }
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    config: String,
    hoogle: String,
    out: String,
    package: String,
    sources: String,
}

struct Module<'src> {
    name: String,
    source: &'src Source,
    text: &'src str,
}

struct Context<'pkg> {
    config: String,
    package: &'pkg str,
}

struct Parent {
    id: String,
    is_class: bool,
    line: usize,
    name: String,
}

/// Run the `haskell_extract` tool with command line arguments and return its exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("haskell_extract", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: haskell_extract --hoogle DIR --sources FILE --out FILE --package NAME [--config TEXT]"
}

fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(
        args,
        &["--hoogle", "--sources", "--out", "--package", "--config"],
    )?;
    let hoogle = flags.one("--hoogle")?;
    let sources = flags.one("--sources")?;
    let out = flags.one("--out")?;
    let package = flags.one("--package")?;
    let config = flags.optional("--config")?.unwrap_or_default();
    Ok(Options {
        config,
        hoogle,
        out,
        package,
        sources,
    })
}

fn run(options: &Options) -> Result<(), HaskellExtractError> {
    let read = |path: &Path| path_io::read_to_string(path).map_err(HaskellExtractError::Read);
    let files: Vec<_> = path_io::read_dir(Path::new(&options.hoogle))
        .map_err(HaskellExtractError::Read)?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    let hoogle = match *files.as_slice() {
        [ref one] => read(one)?,
        [] => {
            return Err(HaskellExtractError::NoHoogleFile {
                dir: options.hoogle.clone(),
            });
        }
        _ => {
            return Err(HaskellExtractError::SeveralHoogleFiles {
                dir: options.hoogle.clone(),
            });
        }
    };
    let sources =
        parse_sources(&read(Path::new(&options.sources))?).map_err(HaskellExtractError::Sources)?;
    let mut texts = BTreeMap::new();
    for source in &sources {
        let text = read(Path::new(&source.exec_path))?;
        texts.extend([(source.exec_path.clone(), text)]);
    }
    let shard = convert(&hoogle, &sources, &texts, &options.package, &options.config)?;
    tool::write_shard(&options.out, &shard).map_err(HaskellExtractError::Write)
}

fn type_declaration(
    context: &Context<'_>,
    current: &Module<'_>,
    module_id: &str,
    line: &str,
    docs: String,
) -> Option<(Symbol, Option<Parent>)> {
    let first = line.split_whitespace().next().unwrap_or_default();
    let words: Vec<&str> = line.split_whitespace().collect();
    let skip = words
        .iter()
        .skip(1)
        .take_while(|word| matches!(**word, "family" | "role"))
        .count();
    if words.get(1) == Some(&"instance") {
        return None;
    }
    let rest_words = words.get(skip.saturating_add(1)..)?;
    let name = declared_name(rest_words, first == "class")?;
    let kind = match first {
        "class" => SymbolKind::Interface,
        "type" => SymbolKind::TypeAlias,
        _ => SymbolKind::Class,
    };
    let id = qualified(module_id, &name);
    let at = line_of(current.text, |text_line| {
        let trimmed = text_line.trim_start();
        trimmed.starts_with(first) && tokens(trimmed).any(|token| token == name)
    });
    let symbol = symbol(context, current, &id, kind, line.to_owned(), docs, at);
    let parent = matches!(kind, SymbolKind::Class | SymbolKind::Interface).then(|| Parent {
        id,
        is_class: first == "class",
        line: at,
        name,
    });
    Some((symbol, parent))
}

fn signature_symbols(
    context: &Context<'_>,
    current: &Module<'_>,
    module_id: &str,
    parent: Option<&Parent>,
    line: &str,
    docs: &str,
) -> Vec<Symbol> {
    let Some((names, sig)) = line.split_once(" :: ") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for raw_name in names.trim_matches(['[', ']']).split(',') {
        let name = raw_name.trim().trim_matches(['(', ')']);
        if name.is_empty() {
            continue;
        }
        let is_field = names.starts_with('[');
        let constructor = !is_field
            && line.starts_with(|ch: char| ch.is_uppercase() || ch == '(')
            && name.starts_with(|ch: char| ch.is_uppercase() || ch == ':');
        let method = parent
            .filter(|owner| owner.is_class && !is_field && !constructor)
            .is_some_and(|owner| sig.starts_with(&format!("{} ", owner.name)));
        let (kind, base, from) = match (parent, is_field, constructor, method) {
            (Some(owner), true, _, _) => (SymbolKind::Field, owner.id.as_str(), owner.line),
            (Some(owner), _, true, _) => (SymbolKind::EnumVariant, owner.id.as_str(), owner.line),
            (Some(owner), _, _, true) => (SymbolKind::Method, owner.id.as_str(), owner.line),
            _ => (SymbolKind::Function, module_id, 1),
        };
        let at = locate(current.text, name, from, constructor);
        let id = qualified(base, name);
        out.push(symbol(
            context,
            current,
            &id,
            kind,
            line.to_owned(),
            docs.to_owned(),
            at,
        ));
    }
    out
}

fn convert(
    hoogle: &str,
    sources: &[Source],
    texts: &BTreeMap<String, String>,
    package: &str,
    config: &str,
) -> Result<DocIr, HaskellExtractError> {
    let mut config_text = format!("hoogle=1;package={package}");
    if !config.is_empty() {
        write!(config_text, ";config={config}").unwrap_or_default();
    }
    let context = Context {
        config: config_text,
        package,
    };
    let mut symbols: Vec<Symbol> = Vec::new();
    let mut module: Option<Module<'_>> = None;
    let mut module_id = String::new();
    let mut parent: Option<Parent> = None;
    let mut doc: Vec<String> = Vec::new();
    for raw in hoogle.lines() {
        let line = raw.trim_end();
        if let Some(comment) = line.strip_prefix("--") {
            let rest = comment.strip_prefix(' ').unwrap_or(comment);
            match rest.strip_prefix('|').or_else(|| rest.strip_prefix('^')) {
                Some(first) => {
                    doc.clear();
                    doc.push(first.trim().to_owned());
                }
                None if !doc.is_empty() => doc.push(rest.trim().to_owned()),
                None => {}
            }
            continue;
        }
        let taken = mem::take(&mut doc);
        let docs = taken.join("\n").trim().to_owned();
        if line.is_empty() || line.starts_with('@') {
            continue;
        }
        if let Some(title) = line.strip_prefix("module ") {
            let name = title.trim().to_owned();
            let found = find_source(sources, texts, &name)?;
            module_id = qualified("", &name);
            parent = None;
            let at = line_of(found.text, |text_line| {
                text_line.trim_start().starts_with("module ")
            });
            symbols.push(symbol(
                &context,
                &found,
                &module_id,
                SymbolKind::Module,
                format!("module {name}"),
                docs,
                at,
            ));
            module = Some(found);
            continue;
        }
        let Some(current) = module.as_ref() else {
            continue;
        };
        let first = line.split_whitespace().next().unwrap_or_default();
        match first {
            "instance" | "infixl" | "infixr" | "infix" | "default" | "deriving" => {}
            "data" | "newtype" | "type" | "class" => {
                if let Some((declared, declared_parent)) =
                    type_declaration(&context, current, &module_id, line, docs)
                {
                    symbols.push(declared);
                    parent = declared_parent;
                }
            }
            _ => {
                symbols.extend(signature_symbols(
                    &context,
                    current,
                    &module_id,
                    parent.as_ref(),
                    line,
                    &docs,
                ));
            }
        }
    }
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    disambiguate_ids(&mut symbols);
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: LANGUAGE.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    documentation_ir::validate_shard(&shard).map_err(HaskellExtractError::InvalidIr)?;
    Ok(shard)
}

fn disambiguate_ids(symbols: &mut [Symbol]) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for symbol in symbols {
        let count = seen.entry(symbol.id.clone()).or_insert(0);
        *count = count.saturating_add(1);
        if *count > 1 {
            symbol.id = format!("{}@{}", symbol.id, count);
        }
    }
}

fn find_source<'src>(
    sources: &'src [Source],
    texts: &'src BTreeMap<String, String>,
    module: &str,
) -> Result<Module<'src>, HaskellExtractError> {
    let wanted = module.replace('.', "/");
    for source in sources {
        for ext in [".hs", ".lhs"] {
            let want = format!("{wanted}{ext}");
            for path in [&source.rel, &source.exec_path] {
                if path == &want || path.ends_with(&format!("/{want}")) {
                    let text = texts.get(&source.exec_path).map_or("", String::as_str);
                    return Ok(Module {
                        name: module.to_owned(),
                        source,
                        text,
                    });
                }
            }
        }
    }
    Err(HaskellExtractError::ModuleNotInManifest {
        module: module.to_owned(),
    })
}

fn tokens(line: &str) -> impl Iterator<Item = &str> {
    line.split(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '\''))
        .filter(|word| !word.is_empty())
}

fn declared_name(words: &[&str], is_class: bool) -> Option<String> {
    let rest = if (is_class || words.contains(&"=>"))
        && let Some(at) = words.iter().position(|word| *word == "=>")
    {
        words.get(at.saturating_add(1)..)?
    } else {
        words
    };
    let head = rest.first()?;
    let word = head.trim_matches(['(', ')']);
    (!word.is_empty()).then(|| word.to_owned())
}

fn line_of(text: &str, matches: impl Fn(&str) -> bool) -> usize {
    text.lines()
        .position(matches)
        .map_or(1, |at| at.saturating_add(1))
}

fn locate(text: &str, name: &str, from: usize, constructor: bool) -> usize {
    let start = from.saturating_sub(1);
    let found = text.lines().enumerate().skip(start).find(|&(_, line)| {
        if constructor {
            return tokens(line).any(|token| token == name);
        }
        let trimmed = line
            .trim_start()
            .trim_start_matches(['{', ','])
            .trim_start();
        let unwrapped = trimmed.strip_prefix('(').unwrap_or(trimmed);
        unwrapped.strip_prefix(name).is_some_and(|tail| {
            let after = tail.trim_start_matches(')').trim_start();
            after.starts_with("::") || after.starts_with(',')
        })
    });
    found.map_or_else(|| from.max(1), |(at, _)| at.saturating_add(1))
}

fn qualified(parent: &str, name: &str) -> String {
    let escaped = if parent.is_empty() {
        name.split('.')
            .map(documentation_ir::escape_id_segment)
            .collect::<Vec<_>>()
            .join(".")
    } else {
        documentation_ir::escape_id_segment(name)
    };
    if parent.is_empty() {
        escaped
    } else {
        format!("{parent}.{escaped}")
    }
}

fn symbol(
    context: &Context<'_>,
    module: &Module<'_>,
    id: &str,
    kind: SymbolKind,
    signature: String,
    docs: String,
    line: usize,
) -> Symbol {
    let _: &String = &module.name;
    Symbol {
        id: format!("{LANGUAGE}:{}:{id}", context.package),
        kind: i32::from(kind),
        signature_text: signature,
        doc_markdown: docs,
        source: Some(SourceRef {
            file: module.source.rel.clone(),
            line: u64::try_from(line.max(1)).unwrap_or(u64::MAX),
            generated: module.source.generated,
        }),
        visibility: i32::from(Visibility::Public),
        extensions: vec![Extension {
            key: KEY_CONFIG.to_owned(),
            value: context.config.as_bytes().to_vec(),
        }],
        ..Symbol::default()
    }
}

#[cfg(test)]
mod lib_tests;
