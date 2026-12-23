mod convert;
mod types;

pub use convert::{Settings, convert};
use documentation_ir::tool::{self, FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum TypescriptExtractError {
    #[error("accessor '{name}' has no signatures")]
    AccessorWithoutSignatures { name: String },
    #[error("TypeDoc literal type holds an array")]
    ArrayLiteral,
    #[error("TypeDoc index signature key has no type")]
    IndexKeyWithoutType,
    #[error("TypeDoc index signature has no key")]
    IndexSignatureWithoutKey,
    #[error("TypeDoc index signature has no type")]
    IndexSignatureWithoutType,
    #[error("invalid IR: {0}")]
    InvalidIr(documentation_ir::Error),
    #[error("TypeDoc JSON is malformed: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("TypeDoc source has no fileName")]
    NoFileName,
    #[error("TypeDoc found no public symbols")]
    NoPublicApi,
    #[error("TypeDoc JSON has no schemaVersion")]
    NoSchemaVersion,
    #[error("TypeDoc reflection '{qualified}' has no signatures")]
    NoSignatures { qualified: String },
    #[error("TypeDoc symbol '{qualified}' has no sources entry")]
    NoSources { qualified: String },
    #[error("TypeDoc JSON is not a project reflection")]
    NotProject,
    #[error(transparent)]
    Read(PathIoError),
    #[error("TypeDoc template literal tail is not a pair")]
    TemplateTailNotPair,
    #[error("TypeDoc type '{kind}' has no '{key}'")]
    TypeMissingField { key: String, kind: String },
    #[error("re-export '{alias}' targets unknown symbol '{target}'")]
    UnknownReexportTarget { alias: String, target: String },
    #[error("re-export '{alias}' does not resolve to a documented symbol")]
    UnresolvedReexport { alias: String },
    #[error("unsupported TypeDoc reflection kind {kind} for '{qualified}'")]
    UnsupportedReflectionKind { kind: u64, qualified: String },
    #[error(
        "TypeDoc JSON schemaVersion '{found}' is not supported, expected '{}'",
        convert::SCHEMA_VERSION
    )]
    UnsupportedSchema { found: String },
    #[error("unsupported TypeDoc type kind '{kind}'")]
    UnsupportedTypeKind { kind: String },
    #[error("parameter '{name}' has no type")]
    UntypedParameter { name: String },
    #[error(transparent)]
    Write(WriteShardError),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub config: String,
    pub out: String,
    pub package: String,
    pub source_prefix: String,
    pub typedoc: String,
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("typescript_extract", usage(), parse, run, args)
}

#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: typescript_extract --typedoc FILE --out FILE --package NAME [--source-prefix DIR] [--config TEXT]"
}

#[inline]
pub fn parse(args: &[String]) -> Result<Options, FlagError> {
    let mut flags = tool::flags(
        args,
        &[
            "--typedoc",
            "--out",
            "--package",
            "--source-prefix",
            "--config",
        ],
    )?;
    let typedoc = flags.one("--typedoc")?;
    let out = flags.one("--out")?;
    let package = flags.one("--package")?;
    let source_prefix = flags.optional("--source-prefix")?.unwrap_or_default();
    let config = flags.optional("--config")?.unwrap_or_default();
    Ok(Options {
        config,
        out,
        package,
        source_prefix,
        typedoc,
    })
}

#[inline]
pub fn run(options: &Options) -> Result<(), TypescriptExtractError> {
    let json = path_io::read_to_string(Path::new(&options.typedoc))
        .map_err(TypescriptExtractError::Read)?;
    let shard = convert(
        &json,
        &Settings {
            config: options.config.clone(),
            package: options.package.clone(),
            source_prefix: options.source_prefix.clone(),
        },
    )?;
    tool::write_shard(&options.out, &shard).map_err(TypescriptExtractError::Write)
}

#[cfg(test)]
mod lib_tests;
