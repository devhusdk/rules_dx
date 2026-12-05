use alloc::fmt;
use core::array;
use core::error::Error;
use core::time::Duration;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process::capture::{Captured, RunError};

use crate::SymbolsError;

#[derive(Debug)]
pub(crate) enum CliError {
    Encode(serde_json::Error),
    Io(PathIoError),
    MissingFlag(&'static str),
    MissingValue(String),
    NoInput(PathBuf),
    NotUtf8(PathBuf),
    Run { source: RunError, tool: PathBuf },
    Symbols(SymbolsError),
    ToolFailed { stderr: String, tool: PathBuf },
    UnknownFlag(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Encode(ref error) => write!(f, "cannot encode manifest: {error}"),
            Self::Io(ref error) => error.fmt(f),
            Self::MissingFlag(flag) => write!(f, "{flag} is required"),
            Self::MissingValue(ref flag) => write!(f, "{flag} needs a value"),
            Self::NoInput(ref path) => write!(f, "{}: no such file", path.display()),
            Self::NotUtf8(ref path) => write!(f, "{} is not UTF-8", path.display()),
            Self::Run {
                ref source,
                ref tool,
            } => write!(f, "cannot run {}: {source}", tool.display()),
            Self::Symbols(ref error) => error.fmt(f),
            Self::ToolFailed {
                ref stderr,
                ref tool,
            } => {
                write!(f, "{} failed: {stderr}", tool.display())
            }
            Self::UnknownFlag(ref flag) => write!(f, "unknown flag {flag}"),
        }
    }
}

impl Error for CliError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Encode(ref error) => Some(error),
            Self::Io(ref error) => Some(error),
            Self::Run {
                ref source,
                tool: _,
            } => Some(source),
            Self::Symbols(ref error) => Some(error),
            Self::MissingFlag(_)
            | Self::MissingValue(_)
            | Self::NoInput(_)
            | Self::NotUtf8(_)
            | Self::ToolFailed { stderr: _, tool: _ }
            | Self::UnknownFlag(_) => None,
        }
    }
}

impl From<SymbolsError> for CliError {
    fn from(error: SymbolsError) -> Self {
        Self::Symbols(error)
    }
}

impl From<PathIoError> for CliError {
    fn from(error: PathIoError) -> Self {
        Self::Io(error)
    }
}

pub(crate) fn parse_flags<const N: usize>(
    args: &[String],
    names: [&'static str; N],
) -> Result<[PathBuf; N], CliError> {
    let mut found: [Option<PathBuf>; N] = array::from_fn(|_| None);
    let mut remaining = args.iter();
    while let Some(flag) = remaining.next() {
        let slot = names
            .iter()
            .position(|name| name == flag)
            .and_then(|at| found.get_mut(at))
            .ok_or_else(|| CliError::UnknownFlag(flag.clone()))?;
        let value = remaining
            .next()
            .ok_or_else(|| CliError::MissingValue(flag.clone()))?;
        *slot = Some(PathBuf::from(value));
    }
    if let Some((name, _)) = names
        .iter()
        .zip(&found)
        .find(|&(_, value)| value.is_none())
    {
        return Err(CliError::MissingFlag(name));
    }
    Ok(found.map(Option::unwrap_or_default))
}

pub(crate) fn run_tool(
    tool: &Path,
    args: &[&OsStr],
    timeout: Duration,
) -> Result<Captured, CliError> {
    let out = dx_process::capture::run_captured(Command::new(tool).args(args), timeout).map_err(
        |source| CliError::Run {
            source,
            tool: tool.to_path_buf(),
        },
    )?;
    if !out.success() {
        return Err(CliError::ToolFailed {
            stderr: out.stderr_text(),
            tool: tool.to_path_buf(),
        });
    }
    Ok(out)
}

pub(crate) fn write_manifest(path: &Path, manifest: &serde_json::Value) -> Result<(), CliError> {
    let mut text = serde_json::to_string_pretty(manifest).map_err(CliError::Encode)?;
    text.push('\n');
    path_io::write_scratch(path, text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn flags_come_back_in_name_order() {
        let [first, second] =
            parse_flags(&args(&["--b", "2", "--a", "1"]), ["--a", "--b"]).expect("flags");
        assert_eq!(first, PathBuf::from("1"));
        assert_eq!(second, PathBuf::from("2"));
    }

    #[test]
    fn bad_flags_are_typed_errors() {
        let names = ["--a", "--b"];
        let unknown = parse_flags(&args(&["--c", "1"]), names).expect_err("unknown");
        assert!(matches!(&unknown, CliError::UnknownFlag(flag) if flag == "--c"));
        let no_value = parse_flags(&args(&["--a"]), names).expect_err("no value");
        assert!(matches!(&no_value, CliError::MissingValue(flag) if flag == "--a"));
        let missing = parse_flags(&args(&["--a", "1"]), names).expect_err("missing");
        assert!(matches!(missing, CliError::MissingFlag("--b")));
        assert_eq!(missing.to_string(), "--b is required");
    }
}
