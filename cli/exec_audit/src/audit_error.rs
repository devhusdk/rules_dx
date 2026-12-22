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
    #[error("could not fetch the {family} advisories for {set}: {detail}")]
    AdvisoryFetch {
        set: String,
        family: String,
        detail: String,
    },
    #[error("could not obtain current advisory data for {set}: {detail}")]
    AdvisoryParse { set: String, detail: String },
    #[error("could not obtain current advisory data for {set}: unsupported set")]
    AdvisoryUnsupported { set: String },
    #[error("could not obtain current advisory data for {set}: {rel} is not valid UTF-8")]
    AdvisoryUtf8 { set: String, rel: String },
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
    LockParse { rel: String, detail: String },
    #[error("dependency set {set} has no lock dx can read; expected {expected}")]
    LockUnsupported { set: String, expected: &'static str },
    #[error("no owning dependency set for {scope:?}; audited sets: {sets}")]
    NoOwningSet { scope: String, sets: String },
    #[error("could not read {rel}: not valid UTF-8")]
    NotUtf8 { rel: String },
    #[error(
        "no advisory data on disk for {set}: {detail} (run once without --offline to download it)"
    )]
    OfflineRequired { set: String, detail: String },
    #[error("could not read {rel}: {error}")]
    Read {
        rel: String,
        #[source]
        error: Error,
    },
    #[error(transparent)]
    SecurityInvalid(SecurityProblem),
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

impl From<AdvisoryLoadError> for AuditError {
    #[inline]
    fn from(source: AdvisoryLoadError) -> Self {
        match source {
            AdvisoryLoadError::Fetch {
                set,
                family,
                detail,
            } => Self::AdvisoryFetch {
                set,
                family,
                detail,
            },
            AdvisoryLoadError::OfflineRequired { set, detail } => {
                Self::OfflineRequired { set, detail }
            }
            AdvisoryLoadError::Parse { set, detail } => Self::AdvisoryParse { set, detail },
            AdvisoryLoadError::Read { rel, error } => Self::Read { rel, error },
            AdvisoryLoadError::Unsupported { set } => Self::AdvisoryUnsupported { set },
            AdvisoryLoadError::Utf8 { set, rel } => Self::AdvisoryUtf8 { set, rel },
        }
    }
}

impl AuditError {
    #[inline]
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match *self {
            Self::AdvisoryUnsupported { .. }
            | Self::AdvisoryUtf8 { .. }
            | Self::AdvisoryParse { .. }
            | Self::AdvisoryFetch { .. } => ErrorCode::AdvisoryRefreshFailed,
            Self::OfflineRequired { .. } => ErrorCode::OfflineRequired,
            Self::NoOwningSet { .. }
            | Self::Read { .. }
            | Self::NotUtf8 { .. }
            | Self::LockMissing { .. }
            | Self::LockParse { .. }
            | Self::LockUnsupported { .. }
            | Self::LicenseInvalid { .. }
            | Self::SecurityInvalid(_)
            | Self::Hub(_) => ErrorCode::AuditFailed,
        }
    }

    fn location(&self) -> Option<Location> {
        match *self {
            Self::AdvisoryUtf8 { ref rel, .. }
            | Self::LockMissing { ref rel }
            | Self::LockParse { ref rel, .. }
            | Self::NotUtf8 { ref rel }
            | Self::Read { ref rel, .. } => Some(Location::new(rel.as_str())),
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

impl From<&AuditError> for DxError {
    #[inline]
    fn from(audit_error: &AuditError) -> Self {
        let message = audit_error.to_string();
        let problem = match *audit_error {
            AuditError::Read { ref error, .. } => Self::from_io(message, error),
            AuditError::AdvisoryFetch { .. } | AuditError::OfflineRequired { .. } => {
                Self::infra(message)
            }
            AuditError::NoOwningSet { .. }
            | AuditError::NotUtf8 { .. }
            | AuditError::AdvisoryUnsupported { .. }
            | AuditError::AdvisoryUtf8 { .. }
            | AuditError::AdvisoryParse { .. }
            | AuditError::LockMissing { .. }
            | AuditError::LockParse { .. }
            | AuditError::LockUnsupported { .. }
            | AuditError::LicenseInvalid { .. }
            | AuditError::SecurityInvalid(_)
            | AuditError::Hub(_) => Self::failure(message),
        };
        problem.with_location(audit_error.location())
    }
}
