extern crate alloc;

mod convert;

pub use convert::{SCHEMA, Settings, convert};
use core::error;
use core::fmt;
use documentation_ir::tool;

use documentation_ir::tool::{FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

#[derive(Debug)]
pub enum ComponentExtractError {
    BadName {
        name: String,
        what: &'static str,
    },
    ComponentsNotArray,
    DottedName {
        name: String,
    },
    DuplicateComponent {
        name: String,
    },
    DuplicateMember {
        component: String,
        member: String,
        what: &'static str,
    },
    InvalidIr(documentation_ir::Error),
    Malformed(serde_json::Error),
    NoComponents,
    Read(PathIoError),
    UnsupportedSchema {
        found: String,
    },
    Write(WriteShardError),
    WrongFramework {
        expected: String,
        found: String,
    },
}

impl fmt::Display for ComponentExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => error.fmt(f),
            Self::Malformed(error) => write!(f, "invalid JSON: {error}"),
            Self::UnsupportedSchema { found } => {
                write!(f, "unsupported schema '{found}', expected '{SCHEMA}'")
            }
            Self::WrongFramework { found, expected } => {
                write!(f, "metadata is for framework '{found}', not '{expected}'")
            }
            Self::ComponentsNotArray => f.write_str("components must be an array"),
            Self::NoComponents => f.write_str("metadata has no components"),
            Self::BadName { what, name } => {
                write!(f, "{what} name '{name}' is empty or has whitespace")
            }
            Self::DottedName { name } => {
                write!(f, "component name '{name}' must not contain '.'")
            }
            Self::DuplicateComponent { name } => write!(f, "duplicate component '{name}'"),
            Self::DuplicateMember {
                what,
                member,
                component,
            } => write!(f, "duplicate {what} '{member}' in component '{component}'"),
            Self::InvalidIr(error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(error) => error.fmt(f),
        }
    }
}

impl error::Error for ComponentExtractError {
    #[inline]
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::Malformed(error) => Some(error),
            Self::Write(error) => Some(error),
            Self::UnsupportedSchema { .. }
            | Self::WrongFramework { .. }
            | Self::ComponentsNotArray
            | Self::NoComponents
            | Self::BadName { .. }
            | Self::DottedName { .. }
            | Self::DuplicateComponent { .. }
            | Self::DuplicateMember { .. }
            | Self::InvalidIr(_) => None,
        }
    }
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
