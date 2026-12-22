extern crate alloc;

mod convert;

pub use convert::{SCHEMA, Settings, convert};
use documentation_ir::tool;

use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ComponentExtractError {
    #[error("{what} name '{name}' is empty or has whitespace")]
    BadName { name: String, what: &'static str },
    #[error("components must be an array")]
    ComponentsNotArray,
    #[error("component name '{name}' must not contain '.'")]
    DottedName { name: String },
    #[error("duplicate component '{name}'")]
    DuplicateComponent { name: String },
    #[error("duplicate {what} '{member}' in component '{component}'")]
    DuplicateMember {
        component: String,
        member: String,
        what: &'static str,
    },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("invalid JSON: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("metadata has no components")]
    NoComponents,
    #[error(transparent)]
    Read(PathIoError),
    #[error("unsupported schema '{found}', expected '{SCHEMA}'")]
    UnsupportedSchema { found: String },
    #[error(transparent)]
    Write(WriteShardError),
    #[error("metadata is for framework '{found}', not '{expected}'")]
    WrongFramework { expected: String, found: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub config: String,
    pub language: String,
    pub meta: String,
    pub out: String,
    pub package: String,
    pub source_prefix: String,
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("component_extract", usage(), parse, run, args)
}

#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: component_extract --meta FILE --out FILE --language NAME --package NAME [--source-prefix DIR] [--config TEXT]"
}

#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(
        args,
        &[
            "--meta",
            "--out",
            "--language",
            "--package",
            "--source-prefix",
            "--config",
        ],
    )?;
    let meta = flags.one("--meta")?;
    let out = flags.one("--out")?;
    let language = flags.one("--language")?;
    let package = flags.one("--package")?;
    let source_prefix = flags.optional("--source-prefix")?.unwrap_or_default();
    let config = flags.optional("--config")?.unwrap_or_default();
    Ok(Options {
        config,
        language,
        meta,
        out,
        package,
        source_prefix,
    })
}

#[inline]
pub fn run(options: &Options) -> Result<(), ComponentExtractError> {
    let json =
        path_io::read_to_string(Path::new(&options.meta)).map_err(ComponentExtractError::Read)?;
    let shard = convert(
        &json,
        &Settings {
            config: options.config.clone(),
            language: options.language.clone(),
            package: options.package.clone(),
            source_prefix: options.source_prefix.clone(),
        },
    )?;
    documentation_ir::validate_shard(&shard).map_err(ComponentExtractError::InvalidIr)?;
    tool::write_shard(&options.out, &shard).map_err(ComponentExtractError::Write)
}

#[cfg(test)]
mod lib_tests;
