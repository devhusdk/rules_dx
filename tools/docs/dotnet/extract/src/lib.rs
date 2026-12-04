//! .NET API JSON to documentation IR shard converter.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod convert;
mod types;

use convert::{Settings, convert};
use types::SCHEMA;

use core::error::Error;
use core::fmt;
use documentation_ir::tool::{
    self, FlagError, PathIoError, SourcesError, WriteShardError, parse_sources, path_io,
};
use std::path::Path;

#[derive(Debug)]
enum DotnetExtractError {
    ApiShape(serde_json::Error),
    DuplicateDocId {
        doc_id: String,
    },
    EmptyName {
        doc_id: String,
    },
    Flag(FlagError),
    IdCollision {
        other: String,
        doc_id: String,
        id: String,
    },
    InvalidIr(documentation_ir::Error),
    Io(PathIoError),
    LanguageMismatch {
        found: String,
        expected: String,
    },
    MalformedApi(serde_json::Error),
    NoId {
        doc_id: String,
    },
    NoItems,
    NoSchema,
    ParentCycle {
        doc_id: String,
    },
    Sources(SourcesError),
    UndeclaredSource {
        doc_id: String,
        file: String,
    },
    UnknownKind {
        kind: String,
    },
    UnknownLanguage {
        language: String,
    },
    UnknownParent {
        doc_id: String,
        parent: String,
    },
    UnsupportedSchema {
        schema: String,
    },
    Write(WriteShardError),
}

impl fmt::Display for DotnetExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flag(error) => error.fmt(f),
            Self::UnknownLanguage { language } => {
                write!(f, "--language must be csharp or fsharp, got '{language}'")
            }
            Self::Io(error) => error.fmt(f),
            Self::Sources(error) => error.fmt(f),
            Self::MalformedApi(error) => write!(f, "API JSON is malformed: {error}"),
            Self::UnsupportedSchema { schema } => write!(
                f,
                "API JSON schema '{schema}' is not supported, expected '{SCHEMA}'"
            ),
            Self::NoSchema => f.write_str("API JSON has no schema"),
            Self::ApiShape(error) => write!(f, "API JSON does not match {SCHEMA}: {error}"),
            Self::LanguageMismatch { found, expected } => {
                write!(f, "API JSON language '{found}' does not match '{expected}'")
            }
            Self::NoItems => f.write_str("API JSON has no public items"),
            Self::DuplicateDocId { doc_id } => write!(f, "duplicate doc id '{doc_id}'"),
            Self::UnknownParent { doc_id, parent } => {
                write!(f, "'{doc_id}' has unknown parent '{parent}'")
            }
            Self::ParentCycle { doc_id } => write!(f, "parent cycle at '{doc_id}'"),
            Self::IdCollision { other, doc_id, id } => write!(
                f,
                "id collision after case folding between '{other}' and '{doc_id}': {id}"
            ),
            Self::EmptyName { doc_id } => write!(f, "'{doc_id}' has an empty name"),
            Self::UnknownKind { kind } => write!(f, "unknown item kind '{kind}'"),
            Self::UndeclaredSource { doc_id, file } => write!(
                f,
                "'{doc_id}' is declared in '{file}', which is not a declared source"
            ),
            Self::NoId { doc_id } => write!(f, "no id for '{doc_id}'"),
            Self::InvalidIr(error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(error) => error.fmt(f),
        }
    }
}

impl Error for DotnetExtractError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Flag(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Sources(error) => Some(error),
            Self::MalformedApi(error) | Self::ApiShape(error) => Some(error),
            Self::Write(error) => Some(error),
            Self::UnknownLanguage { language: _ }
            | Self::UnsupportedSchema { schema: _ }
            | Self::NoSchema
            | Self::LanguageMismatch {
                found: _,
                expected: _,
            }
            | Self::NoItems
            | Self::DuplicateDocId { doc_id: _ }
            | Self::UnknownParent {
                doc_id: _,
                parent: _,
            }
            | Self::ParentCycle { doc_id: _ }
            | Self::IdCollision {
                other: _,
                doc_id: _,
                id: _,
            }
            | Self::EmptyName { doc_id: _ }
            | Self::UnknownKind { kind: _ }
            | Self::UndeclaredSource { doc_id: _, file: _ }
            | Self::NoId { doc_id: _ }
            | Self::InvalidIr(_) => None,
        }
    }
}

impl From<FlagError> for DotnetExtractError {
    fn from(error: FlagError) -> Self {
        Self::Flag(error)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    api: String,
    config: String,
    language: String,
    out: String,
    package: String,
    srcs_file: String,
}

/// Run the dotnet_extract tool with command line arguments and return its exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("dotnet_extract", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: dotnet_extract --api FILE --language csharp|fsharp --package NAME --srcs-file FILE --out FILE [--config TEXT]"
}

fn parse(args: &[String]) -> Result<Options, DotnetExtractError> {
    let mut flags = tool::flags(
        args,
        &[
            "--api",
            "--language",
            "--package",
            "--srcs-file",
            "--config",
            "--out",
        ],
    )?;
    let options = Options {
        api: flags.one("--api")?,
        language: flags.one("--language")?,
        package: flags.one("--package")?,
        srcs_file: flags.one("--srcs-file")?,
        config: flags.optional("--config")?.unwrap_or_default(),
        out: flags.one("--out")?,
    };
    if options.language != "csharp" && options.language != "fsharp" {
        return Err(DotnetExtractError::UnknownLanguage {
            language: options.language,
        });
    }
    Ok(options)
}

fn run(options: &Options) -> Result<(), DotnetExtractError> {
    let read =
        |path: &str| path_io::read_to_string(Path::new(path)).map_err(DotnetExtractError::Io);
    let json = read(&options.api)?;
    let srcs = read(&options.srcs_file)?;
    let shard = convert(
        &json,
        &Settings {
            language: options.language.clone(),
            package: options.package.clone(),
            config: options.config.clone(),
            sources: parse_sources(&srcs).map_err(DotnetExtractError::Sources)?,
        },
    )?;
    tool::write_shard(&options.out, &shard).map_err(DotnetExtractError::Write)
}

#[cfg(test)]
mod lib_tests;
