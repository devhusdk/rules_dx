#[path = "exception_apply.rs"]
mod exception_apply;

#[path = "exception_npm.rs"]
mod exception_npm;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::base::base_text;
use crate::registry::RegistryMirror;
use crate::vuln::{AdvisoryKind, Unassessed, UnassessedReason, VersionScope, same_package};
use chrono::{Datelike as _, NaiveDate};
use dx_error::line_at;
use dx_path::pattern::is_valid_pattern;
use globset::{Glob, GlobBuilder};
use toml::de;

pub use exception_apply::*;
pub(crate) use exception_npm::*;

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
    Package {
        package: String,
        revision: Option<String>,
        set: String,
        source: String,
    },
    Path(String),
    Set(String),
}

impl UncoveredTarget {
    #[must_use]
    #[inline]
    pub fn fields(&self) -> Vec<(&'static str, &str)> {
        match self {
            Self::Package {
                package,
                revision,
                set,
                source,
            } => {
                let revision = revision.as_deref().map(|value| ("revision", value));
                let named = [
                    ("set", set.as_str()),
                    ("package", package),
                    ("source", source),
                ];
                named.into_iter().chain(revision).collect()
            }
            Self::Path(path) => vec![("path", path)],
            Self::Set(set) => vec![("set", set)],
        }
    }

    #[must_use]
    #[inline]
    pub fn label(&self) -> String {
        let values: Vec<&str> = self
            .fields()
            .into_iter()
            .map(|(_, value)| or_unknown(value))
            .collect();
        values.join(":")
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
    pub fn covers_package(&self, name: &str, unassessed: &Unassessed) -> bool {
        matches!(&self.target, UncoveredTarget::Package { package, revision, set, source }
            if set == name
                && matches!(&unassessed.reason, UnassessedReason::Source(found) if found.address() == *source)
                && *revision == unassessed.revision
                && same_package(&unassessed.set, package, &unassessed.package))
    }

    #[must_use]
    #[inline]
    pub fn entry_label(&self) -> String {
        self.target.label()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct SecurityPolicy {
    pub exceptions: Vec<RiskException>,
    pub fail_on: Vec<AdvisoryKind>,
    pub registry_mirrors: Vec<RegistryMirror>,
    pub uncovered: Vec<UncoveredAcceptance>,
}

impl SecurityPolicy {
    #[must_use]
    #[inline]
    pub fn fails_on(&self, kind: AdvisoryKind) -> bool {
        self.fail_on.contains(&kind)
    }

    #[must_use]
    #[inline]
    pub fn is_mirror(&self, registry: &str) -> bool {
        self.registry_mirrors
            .iter()
            .any(|mirror| mirror.covers(registry))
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
    #[error("registry mirror matches no locked package; remove it explicitly")]
    MirrorObsolete,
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
        "uncovered acceptance for {target} matches no uncovered set, package, hub or file; remove it explicitly"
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
#[schemars(extend(
    "oneOf" = [
        {
            "not": {"anyOf": [
                {"required": ["package"]},
                {"required": ["revision"]},
                {"required": ["set"]},
                {"required": ["source"]}
            ]},
            "required": ["path"]
        },
        {
            "not": {"anyOf": [
                {"required": ["package"]},
                {"required": ["path"]},
                {"required": ["revision"]},
                {"required": ["source"]}
            ]},
            "required": ["set"]
        },
        {
            "not": {"required": ["path"]},
            "required": ["set", "package", "source"]
        }
    ]
))]
pub(crate) struct UncoveredEntry {
    expires: String,
    package: Option<String>,
    path: Option<String>,
    reason: String,
    revision: Option<String>,
    set: Option<String>,
    source: Option<String>,
}

impl UncoveredEntry {
    fn build(self, line: usize) -> Result<UncoveredAcceptance, SecurityProblem> {
        let target = match (
            self.set,
            self.package,
            self.source,
            self.revision,
            self.path,
        ) {
            (Some(set), Some(package), Some(source), revision, None) => UncoveredTarget::Package {
                package,
                revision,
                set,
                source,
            },
            (Some(set), None, None, None, None) => UncoveredTarget::Set(set),
            (None, None, None, None, Some(path)) => UncoveredTarget::Path(path),
            _ => {
                return Err(entry_error(
                    line,
                    "[[uncovered]] needs a `set`, a `path`, or a `set`, a `package` and a `source`",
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
    #[schemars(with = "Vec<String>")]
    registry_mirrors: Vec<toml::Spanned<String>>,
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
            package,
            source,
            revision,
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
            fail_on,
            registry_mirrors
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
    let name = acceptance.entry_label();
    let reason = ("reason", acceptance.reason.as_str());
    for (field, value) in acceptance.target.fields().into_iter().chain([reason]) {
        if value.trim().is_empty() {
            return Err(ExceptionProblem::MissingUncoveredField { field });
        }
    }
    if let UncoveredTarget::Path(pattern) = &acceptance.target
        && let Some(Err(error)) = path_glob(pattern)
    {
        return Err(ExceptionProblem::UncoveredBadPattern {
            detail: error.kind().to_string(),
            target: name,
        });
    }
    check_expiry(&acceptance.expires, today).map_err(|problem| match problem {
        ExceptionProblem::Expired {
            expires,
            today: expired_today,
        } => ExceptionProblem::UncoveredExpired {
            expires,
            target: name,
            today: expired_today,
        },
        ExceptionProblem::InvalidDate { value } => ExceptionProblem::UncoveredInvalidDate {
            target: name,
            value,
        },
        other @ (ExceptionProblem::BadLabelPattern { .. }
        | ExceptionProblem::MirrorObsolete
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
    let missing = || SecurityProblem::InvalidToml {
        line: None,
        message: "the security base is missing".to_owned(),
    };
    let base = parse_file(base_text("security").ok_or_else(missing)?)?
        .fail_on
        .ok_or_else(missing)?;
    match text.filter(|body| !body.trim().is_empty()) {
        Some(text) => build_policy(text, parse_file(text)?, base),
        None => build_policy("", SecurityFile::default(), base),
    }
}

fn build_policy(
    text: &str,
    file: SecurityFile,
    base: Vec<AdvisoryKind>,
) -> Result<SecurityPolicy, SecurityProblem> {
    Ok(SecurityPolicy {
        exceptions: file
            .exception
            .into_iter()
            .map(|entry| {
                let line = line_at(text, entry.span().start);
                entry.into_inner().build(line)
            })
            .collect::<Result<_, _>>()?,
        fail_on: file.fail_on.unwrap_or(base),
        registry_mirrors: file
            .registry_mirrors
            .iter()
            .map(|entry| {
                let line = line_at(text, entry.span().start);
                RegistryMirror::parse(line, entry.get_ref()).ok_or_else(|| {
                    entry_error(
                        line,
                        "`registry_mirrors` needs URLs such as https://host/path, without a user, a query or a fragment",
                    )
                })
            })
            .collect::<Result<_, _>>()?,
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
