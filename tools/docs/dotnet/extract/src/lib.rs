extern crate alloc;

mod convert;
mod types;

use convert::{Settings, convert};
use documentation_ir::tool::{
    self, FlagError, PathIoError, SourcesError, WriteShardError, parse_sources, path_io,
};
use std::path::Path;
use types::SCHEMA;

#[derive(Debug, thiserror::Error)]
enum DotnetExtractError {
    #[error("API JSON does not match {SCHEMA}: {0}")]
    ApiShape(#[source] serde_json::Error),
    #[error("duplicate doc id '{doc_id}'")]
    DuplicateDocId { doc_id: String },
    #[error("'{doc_id}' has an empty name")]
    EmptyName { doc_id: String },
    #[error(transparent)]
    Flag(#[from] FlagError),
    #[error("id collision after case folding between '{other}' and '{doc_id}': {id}")]
    IdCollision {
        doc_id: String,
        id: String,
        other: String,
    },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error(transparent)]
    Io(PathIoError),
    #[error("API JSON language '{found}' does not match '{expected}'")]
    LanguageMismatch { expected: String, found: String },
    #[error("API JSON is malformed: {0}")]
    MalformedApi(#[source] serde_json::Error),
    #[error("no id for '{doc_id}'")]
    NoId { doc_id: String },
    #[error("API JSON has no public items")]
    NoItems,
    #[error("API JSON has no schema")]
    NoSchema,
    #[error("parent cycle at '{doc_id}'")]
    ParentCycle { doc_id: String },
    #[error(transparent)]
    Sources(SourcesError),
    #[error("'{doc_id}' is declared in '{file}', which is not a declared source")]
    UndeclaredSource { doc_id: String, file: String },
    #[error("unknown item kind '{kind}'")]
    UnknownKind { kind: String },
    #[error("--language must be csharp or fsharp, got '{language}'")]
    UnknownLanguage { language: String },
    #[error("'{doc_id}' has unknown parent '{parent}'")]
    UnknownParent { doc_id: String, parent: String },
    #[error("API JSON schema '{schema}' is not supported, expected '{SCHEMA}'")]
    UnsupportedSchema { schema: String },
    #[error(transparent)]
    Write(WriteShardError),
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
