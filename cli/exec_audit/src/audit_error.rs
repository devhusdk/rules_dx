use core::fmt::Display;
use dx_adopt::dependency_sets::DependencySetsError;
use dx_audit::advisory_live::AdvisoryLoadError;
use dx_audit::exception::SecurityProblem;
use dx_audit::license_policy::PolicyProblem;
use dx_error::code::ErrorCode;
use dx_error::{DxError, Location};
use dx_exec_core::audit_policy::PolicyError;
use std::io::Error;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuditError {
    #[error(transparent)]
    Advisory(#[from] AdvisoryLoadError),
    #[error(transparent)]
    DependencySets(#[from] DependencySetsError),
    #[error(transparent)]
    Hub(#[from] dx_adopt::AdoptError),
    #[error("invalid license.toml: {error}")]
    LicenseInvalid {
        #[source]
        error: PolicyProblem,
    },
    #[error("could not read {rel}: no such file")]
    LockMissing { rel: String },
    #[error("could not parse {rel}: {detail}")]
    LockParse { rel: String, detail: DxError },
    #[error("{rel} is stale: its input files changed; run `dx generate --apply`")]
    LockStale { rel: String },
    #[error("could not check {rel}: {detail}")]
    LockUnchecked { rel: String, detail: DxError },
    #[error("dependency set {set} has no lock dx can read; expected {expected}")]
    LockUnsupported { set: String, expected: &'static str },
    #[error("no owning dependency set for {scope:?}; audited sets: {sets}")]
    NoOwningSet { scope: String, sets: String },
    #[error("could not read {rel}: not valid UTF-8")]
    NotUtf8 { rel: String },
    #[error("could not read {rel}: {error}")]
    Read {
        rel: String,
        #[source]
        error: Error,
    },
    #[error(transparent)]
    SecurityInvalid(SecurityProblem),
    #[error("could not resolve {directory}, the folder of {package} in {rel}: {error}")]
    Unresolved {
        directory: String,
        #[source]
        error: Error,
        package: String,
        rel: String,
    },
}

impl From<PolicyError> for AuditError {
    #[inline]
    fn from(source: PolicyError) -> Self {
        match source {
            PolicyError::Read { rel, error } => Self::Read { rel, error },
            PolicyError::NotUtf8 { rel } => Self::NotUtf8 { rel },
            PolicyError::SecurityInvalid(problem) => Self::SecurityInvalid(problem),
        }
    }
}

impl AuditError {
    #[inline]
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match *self {
            Self::Advisory(
                AdvisoryLoadError::Fetch { .. }
                | AdvisoryLoadError::Parse { .. }
                | AdvisoryLoadError::Unsupported { .. }
                | AdvisoryLoadError::Utf8 { .. },
            ) => ErrorCode::AdvisoryRefreshFailed,
            Self::Advisory(AdvisoryLoadError::OfflineRequired { .. }) => ErrorCode::OfflineRequired,
            Self::Advisory(AdvisoryLoadError::Read { .. })
            | Self::DependencySets(_)
            | Self::NoOwningSet { .. }
            | Self::Read { .. }
            | Self::NotUtf8 { .. }
            | Self::LockMissing { .. }
            | Self::LockParse { .. }
            | Self::LockStale { .. }
            | Self::LockUnchecked { .. }
            | Self::LockUnsupported { .. }
            | Self::LicenseInvalid { .. }
            | Self::SecurityInvalid(_)
            | Self::Unresolved { .. }
            | Self::Hub(_) => ErrorCode::AuditFailed,
        }
    }

    fn location(&self) -> Option<Location> {
        match *self {
            Self::LockParse {
                ref rel,
                ref detail,
            } => detail
                .location()
                .cloned()
                .or_else(|| Some(Location::new(rel.as_str()))),
            Self::LockMissing { ref rel }
            | Self::LockStale { ref rel }
            | Self::LockUnchecked { ref rel, .. }
            | Self::NotUtf8 { ref rel }
            | Self::Read { ref rel, .. }
            | Self::Unresolved { ref rel, .. } => Some(Location::new(rel.as_str())),
            Self::DependencySets(ref error) => error.location(),
            Self::Hub(ref error) => error.location(),
            Self::LicenseInvalid { ref error } => {
                let line = match *error {
                    PolicyProblem::InvalidLicensesToml { line, .. } => line,
                    _ => None,
                };
                Some(Location::new("license.toml").with_line(line))
            }
            Self::SecurityInvalid(SecurityProblem::InvalidToml { line, .. }) => {
                Some(Location::new("security.toml").with_line(line))
            }
            _ => None,
        }
    }
}

pub(crate) fn entry_problem(
    file: &str,
    line: usize,
    entry: &str,
    problem: &dyn Display,
) -> DxError {
    DxError::failure(format!("{file}:{line}: {entry}: {problem}"))
        .with_location(Some(Location::new(file).with_line(Some(line))))
}

pub(crate) fn joined(problems: &[DxError]) -> Option<DxError> {
    let lines: Vec<&str> = problems.iter().map(DxError::message).collect();
    problems
        .first()
        .map(|first| first.reworded(lines.join("\n")))
}

impl From<&AuditError> for DxError {
    #[inline]
    fn from(audit_error: &AuditError) -> Self {
        let message = audit_error.to_string();
        let problem = match *audit_error {
            AuditError::Read { ref error, .. } | AuditError::Unresolved { ref error, .. } => {
                Self::from_io(message, error)
            }
            AuditError::Advisory(ref error) => return Self::from(error),
            AuditError::DependencySets(ref error) => return Self::from(error),
            AuditError::NoOwningSet { .. }
            | AuditError::NotUtf8 { .. }
            | AuditError::LockMissing { .. }
            | AuditError::LockParse { .. }
            | AuditError::LockStale { .. }
            | AuditError::LockUnchecked { .. }
            | AuditError::LockUnsupported { .. }
            | AuditError::LicenseInvalid { .. }
            | AuditError::SecurityInvalid(_)
            | AuditError::Hub(_) => Self::failure(message),
        };
        problem.with_location(audit_error.location())
    }
}
