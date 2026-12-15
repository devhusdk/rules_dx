mod convert;
mod types;

pub use convert::{Settings, convert};
use core::fmt;
use documentation_ir::tool::{self, FlagError, PathIoError, WriteShardError, path_io};
use std::path::Path;

#[derive(Debug)]
pub enum TypescriptExtractError {
    AccessorWithoutSignatures { name: String },
    ArrayLiteral,
    IndexKeyWithoutType,
    IndexSignatureWithoutKey,
    IndexSignatureWithoutType,
    InvalidIr(documentation_ir::Error),
    Malformed(serde_json::Error),
    NoFileName,
    NoPublicApi,
    NoSchemaVersion,
    NoSignatures { qualified: String },
    NoSources { qualified: String },
    NotProject,
    Read(PathIoError),
    TemplateTailNotPair,
    TypeMissingField { key: String, kind: String },
    UnknownReexportTarget { alias: String, target: String },
    UnresolvedReexport { alias: String },
    UnsupportedReflectionKind { kind: u64, qualified: String },
    UnsupportedSchema { found: String },
    UnsupportedTypeKind { kind: String },
    UntypedParameter { name: String },
    Write(WriteShardError),
}

impl fmt::Display for TypescriptExtractError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::AccessorWithoutSignatures { ref name } => {
                write!(f, "accessor '{name}' has no signatures")
            }
            Self::ArrayLiteral => f.write_str("TypeDoc literal type holds an array"),
            Self::IndexKeyWithoutType => f.write_str("TypeDoc index signature key has no type"),
            Self::IndexSignatureWithoutKey => f.write_str("TypeDoc index signature has no key"),
            Self::IndexSignatureWithoutType => f.write_str("TypeDoc index signature has no type"),
            Self::InvalidIr(ref error) => write!(f, "invalid IR: {error:?}"),
            Self::Malformed(ref error) => write!(f, "TypeDoc JSON is malformed: {error}"),
            Self::NoFileName => f.write_str("TypeDoc source has no fileName"),
            Self::NoPublicApi => f.write_str("TypeDoc found no public symbols"),
            Self::NoSchemaVersion => f.write_str("TypeDoc JSON has no schemaVersion"),
            Self::NoSignatures { ref qualified } => {
                write!(f, "TypeDoc reflection '{qualified}' has no signatures")
            }
            Self::NoSources { ref qualified } => {
                write!(f, "TypeDoc symbol '{qualified}' has no sources entry")
            }
            Self::NotProject => f.write_str("TypeDoc JSON is not a project reflection"),
            Self::Read(ref error) => error.fmt(f),
            Self::TemplateTailNotPair => f.write_str("TypeDoc template literal tail is not a pair"),
            Self::TypeMissingField { ref key, ref kind } => {
                write!(f, "TypeDoc type '{kind}' has no '{key}'")
            }
            Self::UnknownReexportTarget {
                ref alias,
                ref target,
            } => write!(f, "re-export '{alias}' targets unknown symbol '{target}'"),
            Self::UnresolvedReexport { ref alias } => {
                write!(
                    f,
                    "re-export '{alias}' does not resolve to a documented symbol"
                )
            }
            Self::UnsupportedReflectionKind {
                kind,
                ref qualified,
            } => write!(
                f,
                "unsupported TypeDoc reflection kind {kind} for '{qualified}'"
            ),
            Self::UnsupportedSchema { ref found } => write!(
                f,
                "TypeDoc JSON schemaVersion '{found}' is not supported, expected '{}'",
                convert::SCHEMA_VERSION
            ),
            Self::UnsupportedTypeKind { ref kind } => {
                write!(f, "unsupported TypeDoc type kind '{kind}'")
            }
            Self::UntypedParameter { ref name } => write!(f, "parameter '{name}' has no type"),
            Self::Write(ref error) => error.fmt(f),
        }
    }
}

impl core::error::Error for TypescriptExtractError {
    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::Malformed(ref error) => Some(error),
            Self::Read(ref error) => Some(error),
            Self::Write(ref error) => Some(error),
            Self::AccessorWithoutSignatures { .. }
            | Self::ArrayLiteral
            | Self::IndexKeyWithoutType
            | Self::IndexSignatureWithoutKey
            | Self::IndexSignatureWithoutType
            | Self::InvalidIr(_)
            | Self::NoFileName
            | Self::NoPublicApi
            | Self::NoSchemaVersion
            | Self::NoSignatures { .. }
            | Self::NoSources { .. }
            | Self::NotProject
            | Self::TemplateTailNotPair
            | Self::TypeMissingField { .. }
            | Self::UnknownReexportTarget { .. }
            | Self::UnresolvedReexport { .. }
            | Self::UnsupportedReflectionKind { .. }
            | Self::UnsupportedSchema { .. }
            | Self::UnsupportedTypeKind { .. }
            | Self::UntypedParameter { .. } => None,
        }
    }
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
