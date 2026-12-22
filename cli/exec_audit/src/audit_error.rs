use dx_audit::advisory_live::AdvisoryLoadError;
use dx_audit::exception::SecurityProblem;
use dx_audit::license_policy::PolicyProblem;
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_exec_core::audit_policy::PolicyError;
use std::io::Error;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuditError {
    #[error(transparent)]
    Advisory(#[from] AdvisoryLoadError),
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
            | Self::NoOwningSet { .. }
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
}

impl From<&AuditError> for DxError {
    #[inline]
    fn from(audit_error: &AuditError) -> Self {
        let message = audit_error.to_string();
        match *audit_error {
            AuditError::Read { ref error, .. } => Self::from_io(message, error),
            AuditError::Advisory(ref error) => Self::from(error),
            AuditError::NoOwningSet { .. }
            | AuditError::NotUtf8 { .. }
            | AuditError::LockMissing { .. }
            | AuditError::LockParse { .. }
            | AuditError::LockUnsupported { .. }
            | AuditError::LicenseInvalid { .. }
            | AuditError::SecurityInvalid(_)
            | AuditError::Hub(_) => Self::failure(message),
        }
    }
}
