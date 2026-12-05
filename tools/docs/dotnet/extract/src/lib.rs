//! API JSON to documentation IR shard converter for C# and F#.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod convert;
mod types;

use convert::{Settings, convert};
use core::error::Error;
use core::fmt;
use documentation_ir::tool::{
    self, FlagError, PathIoError, SourcesError, WriteShardError, parse_sources, path_io,
};
use std::path::Path;
use types::SCHEMA;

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
        doc_id: String,
        id: String,
        other: String,
    },
    InvalidIr(documentation_ir::Error),
    Io(PathIoError),
    LanguageMismatch {
        expected: String,
        found: String,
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
        match *self {
            Self::Flag(ref error) => error.fmt(f),
            Self::UnknownLanguage { ref language } => {
                write!(f, "--language must be csharp or fsharp, got '{language}'")
            }
            Self::Io(ref error) => error.fmt(f),
            Self::Sources(ref error) => error.fmt(f),
            Self::MalformedApi(ref error) => write!(f, "API JSON is malformed: {error}"),
            Self::UnsupportedSchema { ref schema } => write!(
                f,
                "API JSON schema '{schema}' is not supported, expected '{SCHEMA}'"
            ),
            Self::NoSchema => f.write_str("API JSON has no schema"),
            Self::ApiShape(ref error) => write!(f, "API JSON does not match {SCHEMA}: {error}"),
            Self::LanguageMismatch {
                ref found,
                ref expected,
            } => {
                write!(f, "API JSON language '{found}' does not match '{expected}'")
            }
            Self::NoItems => f.write_str("API JSON has no public items"),
            Self::DuplicateDocId { ref doc_id } => write!(f, "duplicate doc id '{doc_id}'"),
            Self::UnknownParent {
                ref doc_id,
                ref parent,
            } => {
                write!(f, "'{doc_id}' has unknown parent '{parent}'")
            }
            Self::ParentCycle { ref doc_id } => write!(f, "parent cycle at '{doc_id}'"),
            Self::IdCollision {
                ref other,
                ref doc_id,
                ref id,
            } => write!(
                f,
                "id collision after case folding between '{other}' and '{doc_id}': {id}"
            ),
            Self::EmptyName { ref doc_id } => write!(f, "'{doc_id}' has an empty name"),
            Self::UnknownKind { ref kind } => write!(f, "unknown item kind '{kind}'"),
            Self::UndeclaredSource {
                ref doc_id,
                ref file,
            } => write!(
                f,
                "'{doc_id}' is declared in '{file}', which is not a declared source"
            ),
            Self::NoId { ref doc_id } => write!(f, "no id for '{doc_id}'"),
            Self::InvalidIr(ref error) => {
                f.write_str("invalid IR: ")?;
                fmt::Debug::fmt(error, f)
            }
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for DotnetExtractError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        if let Self::Flag(ref error) = *self {
            return Some(error);
        }
        if let Self::Io(ref error) = *self {
            return Some(error);
        }
        if let Self::Sources(ref error) = *self {
            return Some(error);
        }
        if let Self::MalformedApi(ref error) | Self::ApiShape(ref error) = *self {
            return Some(error);
        }
        if let Self::Write(ref error) = *self {
            return Some(error);
        }
        None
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

/// Run the `dotnet_extract` tool with command line arguments and return its exit code.
#[inline]
#[must_use]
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
    let api = flags.one("--api")?;
    let language = flags.one("--language")?;
    let package = flags.one("--package")?;
    let srcs_file = flags.one("--srcs-file")?;
    let config = flags.optional("--config")?.unwrap_or_default();
    let out = flags.one("--out")?;
    let options = Options {
        api,
        config,
        language,
        out,
        package,
        srcs_file,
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
            config: options.config.clone(),
            language: options.language.clone(),
            package: options.package.clone(),
            sources: parse_sources(&srcs).map_err(DotnetExtractError::Sources)?,
        },
    )?;
    tool::write_shard(&options.out, &shard).map_err(DotnetExtractError::Write)
}

#[cfg(test)]
mod lib_tests;
