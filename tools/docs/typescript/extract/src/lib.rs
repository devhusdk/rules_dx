mod convert;
mod types;

pub use convert::{Settings, convert};
use documentation_ir::tool;

use std::fs;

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
