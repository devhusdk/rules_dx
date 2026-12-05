//! Converts `TypeDoc` JSON into one validated `DocIr` shard.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod convert;
mod types;

pub use convert::{Settings, convert};
use documentation_ir::tool;

use std::fs;

/// The inputs of one conversion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The `config` field.
    pub config: String,
    /// The `out` field.
    pub out: String,
    /// The `package` field.
    pub package: String,
    /// The `source_prefix` field.
    pub source_prefix: String,
    /// The `typedoc` field.
    pub typedoc: String,
}

/// Runs `typescript_extract` with the arguments after its name and returns the exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    tool::run_process("typescript_extract", usage(), parse, run, args)
}

/// The usage line shown for a rejected invocation.
#[must_use]
#[inline]
pub fn usage() -> &'static str {
    "usage: typescript_extract --typedoc FILE --out FILE --package NAME [--source-prefix DIR] [--config TEXT]"
}

/// Parses argv into inputs, or returns the rejection text.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(args: &[String]) -> Result<Options, String> {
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

/// Reads, converts, validates and writes one shard, returning the failure text on error.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn run(options: &Options) -> Result<(), String> {
    let json = fs::read_to_string(&options.typedoc)
        .map_err(|error| format!("cannot read {}: {error}", options.typedoc))?;
    let shard = convert(
        &json,
        &Settings {
            config: options.config.clone(),
            package: options.package.clone(),
            source_prefix: options.source_prefix.clone(),
        },
    )?;
    documentation_ir::validate_shard(&shard).map_err(|error| format!("invalid IR: {error:?}"))?;
    tool::write_shard(&options.out, &shard).map_err(String::from)
}

#[cfg(test)]
mod lib_tests;
