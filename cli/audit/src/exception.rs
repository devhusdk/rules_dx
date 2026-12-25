#[path = "exception_apply.rs"]
mod exception_apply;

#[path = "exception_npm.rs"]
mod exception_npm;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::base::base_text;
use crate::vuln::{AdvisoryKind, VersionScope};
use chrono::{Datelike as _, NaiveDate};
use dx_error::line_at;
use dx_path::pattern::is_valid_pattern;
use globset::{Glob, GlobBuilder};
use toml::de;

pub use exception_apply::*;
pub(crate) use exception_npm::*;

const STANDARD_FAIL_ON: [AdvisoryKind; 2] = [AdvisoryKind::Vulnerability, AdvisoryKind::Unsound];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Scanner {
    Oci,
    TrivyConfig,
    TrivyImageConfig,
}

impl Scanner {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Oci => "oci",
            Self::TrivyConfig => "trivy_config",
            Self::TrivyImageConfig => "trivy_image_config",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ExceptionTarget {
    Path(String),
    Scanner(Scanner),
    Set(String),
}

impl ExceptionTarget {
    #[must_use]
    #[inline]
    pub const fn entry(&self) -> (&'static str, &str) {
        match self {
            Self::Path(path) => ("path", path.as_str()),
            Self::Scanner(scanner) => ("scanner", scanner.name()),
            Self::Set(set) => ("set", set.as_str()),
        }
    }

    #[must_use]
    #[inline]
    pub fn is_set(&self, name: &str) -> bool {
        matches!(self, Self::Set(set) if set == name)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum UncoveredTarget {
    Path(String),
    Set(String),
}

impl UncoveredTarget {
    #[must_use]
    #[inline]
    pub const fn entry(&self) -> (&'static str, &str) {
        match self {
            Self::Path(path) => ("path", path.as_str()),
            Self::Set(set) => ("set", set.as_str()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct RiskException {
    pub advisory: String,
    pub expires: String,
    pub line: usize,
    pub package: String,
    pub reason: String,
    pub target: ExceptionTarget,
    pub versions: String,
}

impl RiskException {
    #[must_use]
    #[inline]
    pub fn entry_label(&self) -> String {
        format!(
            "{} on {}",
            or_unknown(&self.advisory),
            or_unknown(&self.package)
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct UncoveredAcceptance {
    pub expires: String,
    pub line: usize,
    pub reason: String,
    pub target: UncoveredTarget,
}

impl UncoveredAcceptance {
    #[must_use]
    #[inline]
    pub fn covers_file(&self, path: &str) -> bool {
        let UncoveredTarget::Path(pattern) = &self.target else {
            return false;
        };
        pattern == path
            || path_glob(pattern)
                .is_some_and(|glob| glob.is_ok_and(|found| found.compile_matcher().is_match(path)))
    }

    #[must_use]
    #[inline]
    pub fn covers_set(&self, name: &str) -> bool {
        matches!(&self.target, UncoveredTarget::Set(set) if set == name)
    }

    #[must_use]
    #[inline]
    pub fn entry_label(&self) -> String {
        or_unknown(self.target.entry().1).to_owned()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct SecurityPolicy {
    pub exceptions: Vec<RiskException>,
    pub fail_on: Vec<AdvisoryKind>,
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
    #[inline]
    pub fn fails_on(&self, kind: AdvisoryKind) -> bool {
        self.fail_on.contains(&kind)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SecurityProblem {
    #[error("security.toml is invalid: {message}")]
    InvalidToml {
        line: Option<usize>,
        message: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct FindingRef {
    pub advisory: String,
    pub package: String,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ExceptionProblem {
    #[error("risk exception expired {expires} (audit date {today}); renewal needs review")]
    Expired { expires: String, today: String },
    #[error("risk exception path {path:?} is not a label pattern such as //app/...")]
    BadLabelPattern { path: String },
    #[error("risk exception has invalid expiration {value:?}; want YYYY-MM-DD")]
    InvalidDate { value: String },
    #[error("risk exception missing {field}")]
    MissingField { field: &'static str },
    #[error("uncovered acceptance missing {field}")]
    MissingUncoveredField { field: &'static str },
    #[error("risk exception for {advisory} on {package} matches no finding; remove it explicitly")]
    Obsolete { advisory: String, package: String },
    #[error(
        "uncovered acceptance for {target} expired {expires} (audit date {today}); renewal needs review"
    )]
    UncoveredExpired {
        expires: String,
        target: String,
        today: String,
    },
    #[error("uncovered acceptance for {target} is not a valid path pattern: {detail}")]
    UncoveredBadPattern { detail: String, target: String },
    #[error("uncovered acceptance for {target} has invalid expiration {value:?}; want YYYY-MM-DD")]
    UncoveredInvalidDate { target: String, value: String },
    #[error(
        "uncovered acceptance for {target} matches no uncovered set, hub or file; remove it explicitly"
    )]
    UncoveredObsolete { target: String },
    #[error(
        "risk exception set {set:?} is no audited dependency set; use path for an image label pattern or scanner for a scanner's findings"
    )]
    UnknownSet { set: String },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [{"required": ["set"]}, {"required": ["path"]}, {"required": ["scanner"]}]))]
pub(crate) struct ExceptionEntry {
    advisory: String,
    expires: String,
    package: String,
    path: Option<String>,
    reason: String,
    scanner: Option<Scanner>,
    set: Option<String>,
    versions: String,
}

impl ExceptionEntry {
    fn build(self, line: usize) -> Result<RiskException, SecurityProblem> {
        let target = match (self.set, self.path, self.scanner) {
            (Some(set), None, None) => ExceptionTarget::Set(set),
            (None, Some(path), None) => ExceptionTarget::Path(path),
            (None, None, Some(scanner)) => ExceptionTarget::Scanner(scanner),
            _ => {
                return Err(entry_error(
                    line,
                    "[[exception]] needs exactly one of `set`, `path` or `scanner`",
                ));
            }
        };
        Ok(RiskException {
            advisory: self.advisory,
            expires: self.expires,
            line,
            package: self.package,
            reason: self.reason,
            target,
            versions: self.versions,
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [{"required": ["set"]}, {"required": ["path"]}]))]
pub(crate) struct UncoveredEntry {
    expires: String,
    path: Option<String>,
    reason: String,
    set: Option<String>,
}

impl UncoveredEntry {
    fn build(self, line: usize) -> Result<UncoveredAcceptance, SecurityProblem> {
        let target = match (self.set, self.path) {
            (Some(set), None) => UncoveredTarget::Set(set),
            (None, Some(path)) => UncoveredTarget::Path(path),
            _ => {
                return Err(entry_error(
                    line,
                    "[[uncovered]] needs exactly one of `set` or `path`",
                ));
            }
        };
        Ok(UncoveredAcceptance {
            expires: self.expires,
            line,
            reason: self.reason,
            target,
        })
    }
}

fn entry_error(line: usize, message: &str) -> SecurityProblem {
    SecurityProblem::InvalidToml {
        line: Some(line),
        message: toml_message(Some(line), message),
    }
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SecurityFile {
    #[serde(default)]
    #[schemars(with = "Vec<ExceptionEntry>")]
    exception: Vec<toml::Spanned<ExceptionEntry>>,
    #[serde(default)]
    fail_on: Option<Vec<AdvisoryKind>>,
    #[serde(default)]
    #[schemars(with = "Vec<UncoveredEntry>")]
    uncovered: Vec<toml::Spanned<UncoveredEntry>>,
}

#[cfg(test)]
impl ExceptionEntry {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            advisory,
            package,
            set,
            path,
            scanner,
            versions,
            reason,
            expires
        })
    }
}

#[cfg(test)]
impl UncoveredEntry {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            set,
            path,
            reason,
            expires
        })
    }
}

#[cfg(test)]
impl SecurityFile {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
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

#[inline]
pub fn validate_exception(exception: &RiskException, today: &str) -> Result<(), ExceptionProblem> {
    for (field, value) in [
        ("advisory", exception.advisory.as_str()),
        ("package", exception.package.as_str()),
        exception.target.entry(),
        ("versions", exception.versions.as_str()),
        ("reason", exception.reason.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(ExceptionProblem::MissingField { field });
        }
    }
    if let ExceptionTarget::Path(path) = &exception.target
        && !is_valid_pattern(path)
    {
        return Err(ExceptionProblem::BadLabelPattern { path: path.clone() });
    }
    check_expiry(&exception.expires, today)
}

#[must_use]
#[inline]
pub fn live_exceptions_for_scanner<'a>(
    policy: &'a SecurityPolicy,
    scanner: Scanner,
    today: &str,
) -> Vec<&'a RiskException> {
    policy
        .exceptions
        .iter()
        .filter(|exception| {
            exception.target == ExceptionTarget::Scanner(scanner)
                && validate_exception(exception, today).is_ok()
        })
        .collect()
}

fn path_glob(pattern: &str) -> Option<Result<Glob, globset::Error>> {
    pattern
        .contains(['*', '{'])
        .then(|| GlobBuilder::new(pattern).literal_separator(true).build())
}

#[inline]
pub fn validate_uncovered(
    acceptance: &UncoveredAcceptance,
    today: &str,
) -> Result<(), ExceptionProblem> {
    let (key, name) = acceptance.target.entry();
    for (field, value) in [(key, name), ("reason", acceptance.reason.as_str())] {
        if value.trim().is_empty() {
            return Err(ExceptionProblem::MissingUncoveredField { field });
        }
    }
    if let UncoveredTarget::Path(pattern) = &acceptance.target
        && let Some(Err(error)) = path_glob(pattern)
    {
        return Err(ExceptionProblem::UncoveredBadPattern {
            detail: error.kind().to_string(),
            target: name.to_owned(),
        });
    }
    check_expiry(&acceptance.expires, today).map_err(|problem| match problem {
        ExceptionProblem::Expired {
            expires,
            today: expired_today,
        } => ExceptionProblem::UncoveredExpired {
            expires,
            target: name.to_owned(),
            today: expired_today,
        },
        ExceptionProblem::InvalidDate { value } => ExceptionProblem::UncoveredInvalidDate {
            target: name.to_owned(),
            value,
        },
        other @ (ExceptionProblem::BadLabelPattern { .. }
        | ExceptionProblem::MissingField { .. }
        | ExceptionProblem::MissingUncoveredField { .. }
        | ExceptionProblem::Obsolete { .. }
        | ExceptionProblem::UncoveredBadPattern { .. }
        | ExceptionProblem::UncoveredExpired { .. }
        | ExceptionProblem::UncoveredInvalidDate { .. }
        | ExceptionProblem::UncoveredObsolete { .. }
        | ExceptionProblem::UnknownSet { .. }) => other,
    })
}

fn parse_date(value: &str) -> Result<NaiveDate, ExceptionProblem> {
    let bytes = value.as_bytes();
    let shaped = bytes.len() == 10
        && bytes.get(4) == Some(&b'-')
        && bytes.get(7) == Some(&b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        Ok(date) if shaped && date.year() >= 1 => Ok(date),
        _ => Err(ExceptionProblem::InvalidDate {
            value: value.to_owned(),
        }),
    }
}

#[inline]
pub fn check_expiry(expires: &str, today: &str) -> Result<(), ExceptionProblem> {
    if parse_date(expires)? <= parse_date(today)? {
        return Err(ExceptionProblem::Expired {
            expires: expires.to_owned(),
            today: today.to_owned(),
        });
    }
    Ok(())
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

fn parse_file(text: &str) -> Result<SecurityFile, SecurityProblem> {
    toml::from_str(text).map_err(|error: de::Error| {
        let line = toml_line(text, &error);
        SecurityProblem::InvalidToml {
            line,
            message: toml_message(line, error.message()),
        }
    })
}

pub(crate) fn toml_line(text: &str, error: &de::Error) -> Option<usize> {
    error.span().map(|span| line_at(text, span.start))
}

pub(crate) fn toml_message(line: Option<usize>, message: &str) -> String {
    match line {
        Some(line) => format!("invalid TOML at line {line}: {message}"),
        None => message.to_owned(),
    }
}

#[inline]
pub fn load_security(text: Option<&str>) -> Result<SecurityPolicy, SecurityProblem> {
    let base_body = base_text("security").ok_or_else(|| SecurityProblem::InvalidToml {
        line: None,
        message: "the security base is missing".to_owned(),
    })?;
    let base = parse_file(base_body)?;
    match text.filter(|body| !body.trim().is_empty()) {
        Some(text) => build_policy(text, parse_file(text)?, base),
        None => build_policy("", SecurityFile::default(), base),
    }
}

fn build_policy(
    text: &str,
    file: SecurityFile,
    base: SecurityFile,
) -> Result<SecurityPolicy, SecurityProblem> {
    let fail_on = file
        .fail_on
        .or(base.fail_on)
        .unwrap_or_else(|| STANDARD_FAIL_ON.to_vec());
    Ok(SecurityPolicy {
        exceptions: file
            .exception
            .into_iter()
            .map(|entry| {
                let line = line_at(text, entry.span().start);
                entry.into_inner().build(line)
            })
            .collect::<Result<_, _>>()?,
        fail_on,
        uncovered: file
            .uncovered
            .into_iter()
            .map(|entry| {
                let line = line_at(text, entry.span().start);
                entry.into_inner().build(line)
            })
            .collect::<Result<_, _>>()?,
    })
}

#[cfg(test)]
#[path = "exception_tests.rs"]
mod exception_tests;
