#[path = "exception_apply.rs"]
mod exception_apply;

#[path = "exception_npm.rs"]
mod exception_npm;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::base::base_text;
use crate::vuln::{AdvisoryKind, VersionScope};
use dx_config::conventions;
use toml::de;

pub use exception_apply::*;
pub(crate) use exception_npm::*;

const STANDARD_FAIL_ON: [AdvisoryKind; 2] = [AdvisoryKind::Vulnerability, AdvisoryKind::Unsound];

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The risk exception type.
#[non_exhaustive]
pub struct RiskException {
    /// The advisory.
    pub advisory: String,
    /// The expires.
    pub expires: String,
    #[serde(skip)]
    /// The line.
    pub line: usize,
    /// The package.
    pub package: String,
    /// The reason.
    pub reason: String,
    /// The set.
    pub set: String,
    /// The versions.
    pub versions: String,
}

impl RiskException {
    #[must_use]
    /// Entry label.
    #[inline]
    pub fn entry_label(&self) -> String {
        format!(
            "{} on {}",
            or_unknown(&self.advisory),
            or_unknown(&self.package)
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The uncovered acceptance type.
#[non_exhaustive]
pub struct UncoveredAcceptance {
    /// The expires.
    pub expires: String,
    #[serde(skip)]
    /// The line.
    pub line: usize,
    /// The reason.
    pub reason: String,
    /// The set.
    pub set: String,
}

impl UncoveredAcceptance {
    #[must_use]
    /// Entry label.
    #[inline]
    pub fn entry_label(&self) -> String {
        or_unknown(&self.set).to_owned()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The security policy type.
#[non_exhaustive]
pub struct SecurityPolicy {
    /// The exceptions.
    pub exceptions: Vec<RiskException>,
    /// The fail on.
    pub fail_on: Vec<AdvisoryKind>,
    /// The uncovered.
    pub uncovered: Vec<UncoveredAcceptance>,
}

impl Default for SecurityPolicy {
    #[inline]
    fn default() -> Self {
        Self {
            exceptions: Vec::new(),
            fail_on: STANDARD_FAIL_ON.to_vec(),
            uncovered: Vec::new(),
        }
    }
}

impl SecurityPolicy {
    #[must_use]
    /// Fails on.
    #[inline]
    pub fn fails_on(&self, kind: AdvisoryKind) -> bool {
        self.fail_on.contains(&kind)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The security problem enum.
pub enum SecurityProblem {
    #[error("security.toml is invalid: {message}")]
    /// The invalid toml variant.
    InvalidToml {
        /// The message.
        message: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The finding ref type.
#[non_exhaustive]
pub struct FindingRef {
    /// The advisory.
    pub advisory: String,
    /// The package.
    pub package: String,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The exception problem enum.
#[non_exhaustive]
pub enum ExceptionProblem {
    #[error("risk exception expired {expires} (audit date {today}); renewal needs review")]
    /// The expired variant.
    Expired {
        /// The expires.
        expires: String,
        /// The today.
        today: String,
    },
    #[error("risk exception has invalid expiration {value:?}; want YYYY-MM-DD")]
    /// The invalid date variant.
    InvalidDate {
        /// The value.
        value: String,
    },
    #[error("risk exception missing {field}")]
    /// The missing field variant.
    MissingField {
        /// The field.
        field: &'static str,
    },
    #[error("uncovered acceptance missing {field}")]
    /// The missing uncovered field variant.
    MissingUncoveredField {
        /// The field.
        field: &'static str,
    },
    #[error("risk exception for {advisory} on {package} matches no finding; remove it explicitly")]
    /// The obsolete variant.
    Obsolete {
        /// The advisory.
        advisory: String,
        /// The package.
        package: String,
    },
    #[error(
        "uncovered acceptance for {set} expired {expires} (audit date {today}); renewal needs review"
    )]
    /// The uncovered expired variant.
    UncoveredExpired {
        /// The expires.
        expires: String,
        /// The set.
        set: String,
        /// The today.
        today: String,
    },
    #[error("uncovered acceptance for {set} has invalid expiration {value:?}; want YYYY-MM-DD")]
    /// The uncovered invalid date variant.
    UncoveredInvalidDate {
        /// The set.
        set: String,
        /// The value.
        value: String,
    },
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SecurityFile {
    #[serde(default)]
    #[schemars(with = "Vec<RiskException>")]
    exception: Vec<toml::Spanned<RiskException>>,
    #[serde(default)]
    fail_on: Option<Vec<AdvisoryKind>>,
    #[expect(
        dead_code,
        reason = "`parse_file` checks it before the rest of the file"
    )]
    schema_version: u32,
    #[serde(default)]
    #[schemars(with = "Vec<UncoveredAcceptance>")]
    uncovered: Vec<toml::Spanned<UncoveredAcceptance>>,
}

#[cfg(test)]
impl RiskException {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            advisory,
            package,
            set,
            versions,
            reason,
            expires,
            line
        })
        .into_iter()
        .filter(|key| *key != "line")
        .collect()
    }
}

#[cfg(test)]
impl UncoveredAcceptance {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            set,
            reason,
            expires,
            line
        })
        .into_iter()
        .filter(|key| *key != "line")
        .collect()
    }
}

#[cfg(test)]
impl SecurityFile {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            schema_version,
            exception,
            uncovered,
            fail_on
        })
    }
}

#[must_use]
pub(crate) fn or_unknown(value: &str) -> &str {
    if value.trim().is_empty() { "?" } else { value }
}

#[must_use]
/// Line of.
#[inline]
pub fn line_of(text: &str, offset: usize) -> usize {
    let end = offset.min(text.len());
    1 + text
        .as_bytes()
        .iter()
        .take(end)
        .filter(|byte| **byte == b'\n')
        .count()
}

/// Validate exception.
#[inline]
pub fn validate_exception(exception: &RiskException, today: &str) -> Result<(), ExceptionProblem> {
    for (field, value) in [
        ("advisory", exception.advisory.as_str()),
        ("package", exception.package.as_str()),
        ("set", exception.set.as_str()),
        ("versions", exception.versions.as_str()),
        ("reason", exception.reason.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(ExceptionProblem::MissingField { field });
        }
    }
    check_expiry(&exception.expires, today)
}

#[must_use]
/// Live exceptions for set.
#[inline]
pub fn live_exceptions_for_set<'a>(
    policy: &'a SecurityPolicy,
    set: &str,
    today: &str,
) -> Vec<&'a RiskException> {
    policy
        .exceptions
        .iter()
        .filter(|exception| exception.set == set && validate_exception(exception, today).is_ok())
        .collect()
}

/// Validate uncovered.
#[inline]
pub fn validate_uncovered(
    acceptance: &UncoveredAcceptance,
    today: &str,
) -> Result<(), ExceptionProblem> {
    for (field, value) in [
        ("set", acceptance.set.as_str()),
        ("reason", acceptance.reason.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(ExceptionProblem::MissingUncoveredField { field });
        }
    }
    check_expiry(&acceptance.expires, today).map_err(|problem| match problem {
        ExceptionProblem::Expired {
            expires,
            today: expired_today,
        } => ExceptionProblem::UncoveredExpired {
            expires,
            set: acceptance.set.clone(),
            today: expired_today,
        },
        ExceptionProblem::InvalidDate { value } => ExceptionProblem::UncoveredInvalidDate {
            set: acceptance.set.clone(),
            value,
        },
        ExceptionProblem::MissingField { field } => ExceptionProblem::MissingField { field },
        ExceptionProblem::MissingUncoveredField { field } => {
            ExceptionProblem::MissingUncoveredField { field }
        }
        ExceptionProblem::UncoveredInvalidDate { set, value } => {
            ExceptionProblem::UncoveredInvalidDate { set, value }
        }
        ExceptionProblem::UncoveredExpired {
            set,
            expires,
            today: expired_today,
        } => ExceptionProblem::UncoveredExpired {
            expires,
            set,
            today: expired_today,
        },
        ExceptionProblem::Obsolete { advisory, package } => {
            ExceptionProblem::Obsolete { advisory, package }
        }
    })
}

/// Check expiry.
#[inline]
pub fn check_expiry(expires: &str, today: &str) -> Result<(), ExceptionProblem> {
    use dx_config::conventions::{self, ConventionProblem};
    conventions::check_expiry(expires, today).map_err(|problem| {
        let invalid = |other: ConventionProblem| ExceptionProblem::InvalidDate {
            value: other.to_string(),
        };
        match problem {
            ConventionProblem::Expired {
                expires: expired_on,
                today: expired_today,
            } => ExceptionProblem::Expired {
                expires: expired_on,
                today: expired_today,
            },
            ConventionProblem::InvalidDate { value } => ExceptionProblem::InvalidDate { value },
            ConventionProblem::MissingSchemaVersion => {
                invalid(ConventionProblem::MissingSchemaVersion)
            }
            ConventionProblem::BadSchemaVersion { found } => {
                invalid(ConventionProblem::BadSchemaVersion { found })
            }
            ConventionProblem::UnsupportedSchemaVersion { found } => {
                invalid(ConventionProblem::UnsupportedSchemaVersion { found })
            }
            ConventionProblem::EmptyField { field } => {
                invalid(ConventionProblem::EmptyField { field })
            }
            ConventionProblem::BadPattern { value } => {
                invalid(ConventionProblem::BadPattern { value })
            }
        }
    })
}

#[must_use]
pub(crate) fn cargo_assess(scope: &str, version: &str) -> VersionScope {
    if scope.trim().is_empty() {
        return VersionScope::Unaffected;
    }
    let Ok(requirements) = semver::VersionReq::parse(scope) else {
        return VersionScope::Incomplete;
    };
    let Ok(version_parsed) = semver::Version::parse(version) else {
        return VersionScope::Incomplete;
    };
    if requirements.matches(&version_parsed) {
        VersionScope::Affected
    } else {
        VersionScope::Unaffected
    }
}

#[cfg(test)]
#[must_use]
/// Version in scope.
#[inline]
pub fn version_in_scope(scope: &str, version: &str) -> bool {
    cargo_assess(scope, version) == VersionScope::Affected
}

fn parse_file(text: &str) -> Result<SecurityFile, SecurityProblem> {
    let invalid = |message: String| SecurityProblem::InvalidToml { message };
    let table: toml::Table = text.parse().map_err(|error: de::Error| {
        invalid(toml_message(text, &error, error.message().to_owned()))
    })?;
    conventions::check_schema_version(table.get("schema_version"))
        .map_err(|problem| invalid(problem.to_string()))?;
    toml::from_str(text)
        .map_err(|error: de::Error| invalid(toml_message(text, &error, error.message().to_owned())))
}

pub(crate) fn toml_message(text: &str, error: &de::Error, message: String) -> String {
    match error.span() {
        Some(span) => format!(
            "invalid TOML at line {}: {message}",
            line_of(text, span.start)
        ),
        None => message,
    }
}

/// Load security.
#[inline]
pub fn load_security(text: Option<&str>) -> Result<SecurityPolicy, SecurityProblem> {
    let base_body = base_text("security").ok_or_else(|| SecurityProblem::InvalidToml {
        message: "the security base is missing".to_owned(),
    })?;
    let base = parse_file(base_body)?;
    match text.filter(|body| !body.trim().is_empty()) {
        Some(text) => Ok(build_policy(text, parse_file(text)?, base)),
        None => Ok(build_policy("", SecurityFile::default(), base)),
    }
}

fn build_policy(text: &str, file: SecurityFile, base: SecurityFile) -> SecurityPolicy {
    let fail_on = file
        .fail_on
        .or(base.fail_on)
        .unwrap_or_else(|| STANDARD_FAIL_ON.to_vec());
    SecurityPolicy {
        exceptions: file
            .exception
            .into_iter()
            .map(|entry| {
                let line = line_of(text, entry.span().start);
                RiskException {
                    line,
                    ..entry.into_inner()
                }
            })
            .collect(),
        fail_on,
        uncovered: file
            .uncovered
            .into_iter()
            .map(|entry| {
                let line = line_of(text, entry.span().start);
                UncoveredAcceptance {
                    line,
                    ..entry.into_inner()
                }
            })
            .collect(),
    }
}

#[cfg(test)]
#[path = "exception_tests.rs"]
mod exception_tests;
