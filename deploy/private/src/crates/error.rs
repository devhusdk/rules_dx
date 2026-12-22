use super::manifest_name;
use crate::api_compat::ApiCheckError;
use crate::run::Refusal;
use crate::stage::StageError;
use alloc::fmt;
use core::error::Error;
use dx_atomic_fs::path_io::PathIoError;
use dx_process_core::capture::RunError;
use std::io;

#[non_exhaustive]
#[derive(Debug)]
pub(crate) enum CratesError {
    ApiCheck(ApiCheckError),
    BaselineExport(ApiCheckError),
    CargoFailed {
        command: &'static str,
        status: String,
        lines: Vec<String>,
    },
    ChecksumMismatch {
        file_name: String,
        expected: String,
        got: String,
    },
    Fetch(ApiCheckError),
    ForeignMember {
        file_name: String,
        member: String,
        reason: &'static str,
    },
    InvalidCrate {
        file_name: String,
        source: io::Error,
    },
    Io(PathIoError),
    NameMismatch {
        found: Option<String>,
        target: String,
    },
    NoManifest,
    NotPublished {
        name: String,
        version: String,
    },
    Paths(io::Error),
    Refused(Refusal),
    Run(RunError),
    Stage(StageError),
    StagedNoManifest,
    TempDir(io::Error),
}

impl fmt::Display for CratesError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) => {
                write!(f, "crates_deploy: {source}")
            }
            Self::Stage(ref source) => write!(f, "crates_deploy: {source}"),
            Self::NoManifest => write!(
                f,
                "crates_deploy: crate has no {}; refusing",
                manifest_name()
            ),
            Self::StagedNoManifest => write!(
                f,
                "crates_deploy: staged crate is missing {}; refusing",
                manifest_name()
            ),
            Self::NameMismatch {
                ref found,
                ref target,
            } => write!(
                f,
                "crates_deploy: {} is {}, target is {target}; refusing",
                manifest_name(),
                found.as_deref().unwrap_or("(not a plain value)")
            ),
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::Io(ref source) => write!(f, "crates_deploy: {source}"),
            Self::Run(ref source) => write!(f, "crates_deploy: {source}"),
            Self::CargoFailed {
                command,
                ref status,
                ref lines,
            } => {
                write!(f, "crates_deploy: {command} failed with {status}")?;
                for line in lines {
                    write!(f, "\ncargo: {line}")?;
                }
                Ok(())
            }
            Self::BaselineExport(ref source) => write!(f, "crates_deploy: api compat: {source}"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
            Self::NotPublished {
                ref name,
                ref version,
            } => {
                write!(f, "crates_deploy: crates.io does not list {name} {version}")
            }
            Self::ChecksumMismatch {
                ref file_name,
                ref expected,
                ref got,
            } => write!(
                f,
                "crates_deploy: {file_name} has sha256 {got}, the index lists {expected}; refusing"
            ),
            Self::ForeignMember {
                ref file_name,
                ref member,
                reason,
            } => write!(
                f,
                "crates_deploy: {file_name} member {member} {reason}; refusing"
            ),
            Self::Fetch(ref source) => write!(f, "crates_deploy: {source}"),
            Self::InvalidCrate {
                ref file_name,
                ref source,
            } => {
                write!(
                    f,
                    "crates_deploy: {file_name} is not a valid crate: {source}"
                )
            }
        }
    }
}

impl Error for CratesError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Paths(ref source)
            | Self::TempDir(ref source)
            | Self::InvalidCrate { ref source, .. } => Some(source),
            Self::Stage(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::Refused(ref source) => Some(source),
            Self::Run(ref source) => Some(source),
            Self::BaselineExport(ref source)
            | Self::ApiCheck(ref source)
            | Self::Fetch(ref source) => Some(source),
            Self::NoManifest
            | Self::StagedNoManifest
            | Self::NameMismatch { .. }
            | Self::CargoFailed { .. }
            | Self::NotPublished { .. }
            | Self::ChecksumMismatch { .. }
            | Self::ForeignMember { .. } => None,
        }
    }
}
