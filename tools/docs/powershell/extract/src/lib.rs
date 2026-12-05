//! PowerShell API JSON to documentation IR shard converter.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod convert;
mod exports;
mod types;

use convert::{Settings, convert};
use types::SCHEMA;

use core::error::Error;
use core::fmt;
use documentation_ir::tool::{self, FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

#[derive(Debug)]
struct Duplicate {
    first: String,
    first_line: u64,
    first_rel: String,
    line: u64,
    name: String,
    reason: &'static str,
    rel: String,
}

#[derive(Debug)]
enum PowershellExtractError {
    ApiShape(serde_json::Error),
    BadFunctionsToExport { rel: String, value: String },
    BinaryRootModule { rel: String, root: String },
    DuplicateFunction(Box<Duplicate>),
    DynamicExport { rel: String },
    InvalidIr(documentation_ir::Error),
    Io(PathIoError),
    MalformedApi(serde_json::Error),
    NoExports,
    NoSchema,
    UndefinedExport { pattern: String, rel: String },
    UnsupportedSchema { schema: String },
    Write(WriteShardError),
}

impl fmt::Display for PowershellExtractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Io(ref error) => error.fmt(f),
            Self::MalformedApi(ref error) => write!(f, "API JSON is malformed: {error}"),
            Self::UnsupportedSchema { ref schema } => write!(
                f,
                "API JSON schema '{schema}' is not supported, expected '{SCHEMA}'"
            ),
            Self::NoSchema => f.write_str("API JSON has no schema"),
            Self::ApiShape(ref error) => write!(f, "API JSON does not match {SCHEMA}: {error}"),
            Self::BinaryRootModule { ref rel, ref root } => write!(
                f,
                "{rel}: RootModule '{root}' is a binary module, which is not supported"
            ),
            Self::BadFunctionsToExport { ref rel, ref value } => write!(
                f,
                "{rel}: FunctionsToExport '{value}' must be '*' or a list"
            ),
            Self::DynamicExport { ref rel } => write!(
                f,
                "{rel}: Export-ModuleMember -Function is not a literal list"
            ),
            Self::UndefinedExport {
                ref pattern,
                ref rel,
            } => write!(
                f,
                "{rel}: exports '{pattern}' but no source file defines it"
            ),
            Self::NoExports => f.write_str("the module exports no functions"),
            Self::DuplicateFunction(ref duplicate) => {
                let &Duplicate {
                    ref first,
                    ref first_line,
                    ref first_rel,
                    ref line,
                    ref name,
                    ref reason,
                    ref rel,
                } = duplicate.as_ref();
                write!(
                    f,
                    "{rel}:{line}: function '{name}' {reason} '{first}' at {first_rel}:{first_line}"
                )
            }
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl Error for PowershellExtractError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn description(&self) -> &str {
        "description() is deprecated; use Display"
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::MalformedApi(ref error) | Self::ApiShape(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::UnsupportedSchema { .. }
            | Self::NoSchema
            | Self::BinaryRootModule { .. }
            | Self::BadFunctionsToExport { .. }
            | Self::DynamicExport { .. }
            | Self::UndefinedExport { .. }
            | Self::NoExports
            | Self::DuplicateFunction(_)
            | Self::InvalidIr(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    api: String,
    config: String,
    out: String,
    package: String,
}

/// Run the `powershell_extract` tool with command line arguments and return its exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("powershell_extract", usage(), parse, run, args)
}

const fn usage() -> &'static str {
    "usage: powershell_extract --api FILE --out FILE --package NAME [--config TEXT]"
}

fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(args, &["--api", "--out", "--package", "--config"])?;
    let api = flags.one("--api")?;
    let out = flags.one("--out")?;
    let package = flags.one("--package")?;
    let config = flags.optional("--config")?.unwrap_or_default();
    Ok(Options {
        api,
        config,
        out,
        package,
    })
}

fn run(options: &Options) -> Result<(), PowershellExtractError> {
    let json =
        path_io::read_to_string(Path::new(&options.api)).map_err(PowershellExtractError::Io)?;
    let shard = convert(
        &json,
        &Settings {
            config: options.config.clone(),
            package: options.package.clone(),
        },
    )?;
    tool::write_shard(&options.out, &shard).map_err(PowershellExtractError::Write)
}

#[cfg(test)]
mod lib_tests;
