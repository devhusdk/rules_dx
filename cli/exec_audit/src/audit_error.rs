use dx_audit::advisory::CODE_ADVISORY_REFRESH_FAILED;
use dx_audit::advisory_live::AdvisoryLoadError;
use dx_audit::exception::SecurityProblem;
use dx_audit::license_policy::PolicyProblem;
use dx_error::DxError;
use dx_exec_core::audit_policy::PolicyError;
use dx_exec_core::common::CODE_AUDIT_FAILED;
use dx_exec_core::common::CODE_OFFLINE_REQUIRED;
use std::io::Error;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuditError {
    #[error("advisory_refresh_failed: could not fetch the {family} advisories for {set}: {detail}")]
    AdvisoryFetch {
        set: String,
        family: String,
        detail: String,
    },
    #[error("advisory_refresh_failed: could not obtain current advisory data for {set}: {detail}")]
    AdvisoryParse { set: String, detail: String },
    #[error(
        "advisory_refresh_failed: could not obtain current advisory data for {set}: unsupported set"
    )]
    AdvisoryUnsupported { set: String },
    #[error(
        "advisory_refresh_failed: could not obtain current advisory data for {set}: {rel} is not valid UTF-8"
    )]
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
        "offline_required: no advisory data on disk for {set}: {detail} (run once without --offline to download it)"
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
    pub const fn code(&self) -> &'static str {
        match *self {
            Self::AdvisoryUnsupported { .. }
            | Self::AdvisoryUtf8 { .. }
            | Self::AdvisoryParse { .. }
            | Self::AdvisoryFetch { .. } => CODE_ADVISORY_REFRESH_FAILED,
            Self::OfflineRequired { .. } => CODE_OFFLINE_REQUIRED,
            Self::NoOwningSet { .. }
            | Self::Read { .. }
            | Self::NotUtf8 { .. }
            | Self::LockMissing { .. }
            | Self::LockParse { .. }
            | Self::LockUnsupported { .. }
            | Self::LicenseInvalid { .. }
            | Self::SecurityInvalid(_)
            | Self::Hub(_) => CODE_AUDIT_FAILED,
        }
    }
}

impl From<&AuditError> for DxError {
    #[inline]
    fn from(audit_error: &AuditError) -> Self {
        let message = audit_error.to_string();
        match *audit_error {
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
        }
    }
}
