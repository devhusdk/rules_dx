mod capnproto;
mod flatbuffers;
mod item;
mod lexer;
#[cfg(test)]
mod lib_tests;
mod openapi;
mod thrift;

use std::collections::BTreeSet;
use std::path::Path;

use documentation_ir::proto::{DocIr, Relations, SourceRef, Symbol, Visibility};
use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use documentation_ir::{escape_segment, is_valid_package, sorted_shard};

use crate::item::Item;
pub use crate::lexer::SyntaxError;
use crate::openapi::Documents;
pub use crate::openapi::SpecError;

#[derive(Debug, thiserror::Error)]
pub enum ArgsError {
    #[error(transparent)]
    Flag(#[from] FlagError),
    #[error("{flag} '{value}' is not FILE=SRC")]
    NotPair { flag: &'static str, value: String },
    #[error("--language '{0}' is not api_spec, capnproto, flatbuffers or thrift")]
    UnknownLanguage(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("invalid package '{0}'")]
    InvalidPackage(String),
    #[error(transparent)]
    Read(PathIoError),
    #[error(transparent)]
    Spec(#[from] SpecError),
    #[error("{file}: {error}")]
    Syntax { error: SyntaxError, file: String },
    #[error(transparent)]
    Write(WriteShardError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    ApiSpec,
    Capnproto,
    Flatbuffers,
    Thrift,
}

impl Language {
    const fn name(self) -> &'static str {
        match self {
            Self::ApiSpec => "api_spec",
            Self::Capnproto => "capnproto",
            Self::Flatbuffers => "flatbuffers",
            Self::Thrift => "thrift",
        }
    }

    fn parse(name: &str) -> Result<Self, ArgsError> {
        [
            Self::ApiSpec,
            Self::Capnproto,
            Self::Flatbuffers,
            Self::Thrift,
        ]
        .into_iter()
        .find(|language| language.name() == name)
        .ok_or_else(|| ArgsError::UnknownLanguage(name.to_owned()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub file: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub generated: Vec<String>,
    pub language: Language,
    pub out: String,
    pub package: String,
    pub refs: Vec<Input>,
    pub root: String,
    pub schemas: Vec<Input>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub source: String,
    pub text: String,
}

fn pairs(flag: &'static str, values: Vec<String>) -> Result<Vec<Input>, ArgsError> {
    values
        .into_iter()
        .map(|value| match value.split_once('=') {
            Some((file, source)) if !file.is_empty() && !source.is_empty() => Ok(Input {
                file: file.to_owned(),
                source: source.to_owned(),
            }),
            _ => Err(ArgsError::NotPair { flag, value }),
        })
        .collect()
}

pub fn parse(args: &[String]) -> Result<Options, ArgsError> {
    let mut flags = documentation_ir::tool::flags(
        args,
        &[
            "--generated",
            "--language",
            "--out",
            "--package",
            "--ref",
            "--root",
            "--schema",
        ],
    )?;
    Ok(Options {
        generated: flags.many("--generated"),
        language: Language::parse(&flags.one("--language")?)?,
        out: flags.one("--out")?,
        package: flags.one("--package")?,
        refs: pairs("--ref", flags.many("--ref"))?,
        root: flags.optional("--root")?.unwrap_or_default(),
        schemas: pairs("--schema", flags.many("--schema"))?,
    })
}

fn read(inputs: &[Input]) -> Result<Vec<Document>, ExtractError> {
    inputs
        .iter()
        .map(|input| {
            Ok(Document {
                source: input.source.clone(),
                text: path_io::read_to_string(Path::new(&input.file))
                    .map_err(ExtractError::Read)?,
            })
        })
        .collect()
}

pub fn run(options: &Options) -> Result<(), ExtractError> {
    let shard = convert(&read(&options.schemas)?, &read(&options.refs)?, options)?;
    documentation_ir::tool::write_shard(&options.out, &shard).map_err(ExtractError::Write)
}

fn module_of(source: &str, root: &str) -> String {
    let inside = source
        .strip_prefix(root)
        .map_or(source, |rest| rest.trim_start_matches('/'));
    Path::new(inside)
        .with_extension("")
        .to_string_lossy()
        .into_owned()
}

pub fn convert(
    documents: &[Document],
    refs: &[Document],
    options: &Options,
) -> Result<DocIr, ExtractError> {
    if !is_valid_package(&options.package) {
        return Err(ExtractError::InvalidPackage(options.package.clone()));
    }
    let specs = match options.language {
        Language::ApiSpec => Documents::parse(documents.iter().chain(refs))?,
        Language::Capnproto | Language::Flatbuffers | Language::Thrift => Documents::default(),
    };
    let mut symbols = Vec::new();
    for document in documents {
        let module = [module_of(&document.source, &options.root)];
        let syntax = |error| ExtractError::Syntax {
            error,
            file: document.source.clone(),
        };
        let items = match options.language {
            Language::ApiSpec => specs.items(&document.source, &module)?,
            Language::Capnproto => capnproto::items(&document.text, &module).map_err(syntax)?,
            Language::Flatbuffers => flatbuffers::items(&document.text).map_err(syntax)?,
            Language::Thrift => thrift::items(&document.text, &module).map_err(syntax)?,
        };
        let generated = options.generated.contains(&document.source);
        symbols.extend(symbols_of(items, &document.source, generated, options));
    }
    sorted_shard(options.language.name(), &options.package, symbols)
        .map_err(ExtractError::InvalidIr)
}

fn symbols_of(items: Vec<Item>, source: &str, generated: bool, options: &Options) -> Vec<Symbol> {
    let id_of = |path: &[String]| {
        let segments: Vec<String> = path.iter().map(|segment| escape_segment(segment)).collect();
        format!(
            "{}:{}:{}",
            options.language.name(),
            options.package,
            segments.join(".")
        )
    };
    let paths: BTreeSet<Vec<String>> = items.iter().map(|item| item.path.clone()).collect();
    items
        .into_iter()
        .map(|item| {
            let parent = (1..item.path.len())
                .rev()
                .filter_map(|length| item.path.get(..length))
                .find(|prefix| paths.contains(*prefix));
            Symbol {
                id: id_of(&item.path),
                kind: item.kind.into(),
                signature_text: item.signature,
                doc_markdown: item.doc.trim().to_owned(),
                params: item.params,
                returns: item.returns,
                source: Some(SourceRef {
                    file: source.to_owned(),
                    line: item.line,
                    generated,
                }),
                visibility: Visibility::Public.into(),
                relations: parent.map(|path| Relations {
                    member_of: vec![id_of(path)],
                    ..Relations::default()
                }),
                display_name: item.display.unwrap_or_else(|| item.path.join(".")),
                ..Symbol::default()
            }
        })
        .collect()
}

#[inline]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("schema_extract", usage(), parse, run, args)
}

#[inline]
#[must_use]
pub const fn usage() -> &'static str {
    "usage: schema_extract --language api_spec|capnproto|flatbuffers|thrift --package NAME --out FILE [--root DIR] [--schema FILE=SRC]... [--ref FILE=SRC]... [--generated SRC]..."
}
