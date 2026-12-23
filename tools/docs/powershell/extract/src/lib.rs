extern crate alloc;

mod convert;
mod exports;
mod types;

use convert::{Settings, convert};
use types::SCHEMA;

use documentation_ir::tool::{self, FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
#[error("{rel}:{line}: function '{name}' {reason} '{first}' at {first_rel}:{first_line}")]
struct Duplicate {
    first: String,
    first_line: u64,
    first_rel: String,
    line: u64,
    name: String,
    reason: &'static str,
    rel: String,
}

#[derive(Debug, thiserror::Error)]
enum PowershellExtractError {
    #[error("API JSON does not match {SCHEMA}: {0}")]
    ApiShape(#[source] serde_json::Error),
    #[error("{rel}: FunctionsToExport '{value}' must be '*' or a list")]
    BadFunctionsToExport { rel: String, value: String },
    #[error("{rel}: RootModule '{root}' is a binary module, which is not supported")]
    BinaryRootModule { rel: String, root: String },
    #[error(transparent)]
    DuplicateFunction(Box<Duplicate>),
    #[error("{rel}: Export-ModuleMember -Function is not a literal list")]
    DynamicExport { rel: String },
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error(transparent)]
    Io(PathIoError),
    #[error("API JSON is malformed: {0}")]
    MalformedApi(#[source] serde_json::Error),
    #[error("the module exports no functions")]
    NoExports,
    #[error("API JSON has no schema")]
    NoSchema,
    #[error("{rel}: exports '{pattern}' but no source file defines it")]
    UndefinedExport { pattern: String, rel: String },
    #[error("API JSON schema '{schema}' is not supported, expected '{SCHEMA}'")]
    UnsupportedSchema { schema: String },
    #[error(transparent)]
    Write(WriteShardError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Options {
    api: String,
    config: String,
    out: String,
    package: String,
}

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
