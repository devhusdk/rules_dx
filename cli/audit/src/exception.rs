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
pub struct PackageTarget {
    pub package: String,
    pub revision: Option<String>,
    pub set: String,
    pub source: String,
}

impl PackageTarget {
    #[must_use]
    #[inline]
    pub fn fields(&self) -> Vec<(&'static str, &str)> {
        let revision = self.revision.as_deref().map(|value| ("revision", value));
        let named = [
            ("set", self.set.as_str()),
            ("package", self.package.as_str()),
            ("source", self.source.as_str()),
        ];
        named.into_iter().chain(revision).collect()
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
pub struct PackageException {
    pub expires: String,
    pub line: usize,
    pub reason: String,
    pub target: PackageTarget,
}

impl PackageException {
    #[must_use]
    #[inline]
    pub fn covers_package(&self, name: &str, unassessed: &Unassessed) -> bool {
        let target = &self.target;
        target.set == name
            && matches!(&unassessed.reason, UnassessedReason::Source(found) if found.acceptable_address().as_ref() == Some(&target.source))
            && target.revision == unassessed.revision
            && same_package(&unassessed.set, &target.package, &unassessed.package)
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
    pub packages: Vec<PackageException>,
    pub registry_mirrors: Vec<RegistryMirror>,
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
    #[error("registry mirror matches no locked package; remove it explicitly")]
    MirrorObsolete,
    #[error("risk exception for {advisory} on {package} matches no finding; remove it explicitly")]
    Obsolete { advisory: String, package: String },
    #[error(
        "risk exception for {target} matches no package from outside a registry; remove it explicitly"
    )]
    PackageObsolete { target: String },
    #[error(
        "risk exception set {set:?} is no audited dependency set; use path for an image label pattern or scanner for a scanner's findings"
    )]
    UnknownSet { set: String },
}

enum Accepted {
    Advisory(RiskException),
    Package(PackageException),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [
    {
        "required": ["advisory", "versions"],
        "properties": {"source": false, "revision": false},
        "oneOf": [{"required": ["set"]}, {"required": ["path"]}, {"required": ["scanner"]}],
    },
    {
        "required": ["set", "source"],
        "properties": {"advisory": false, "versions": false, "path": false, "scanner": false},
    },
]))]
pub(crate) struct ExceptionEntry {
    advisory: Option<String>,
    expires: String,
    package: String,
    path: Option<String>,
    reason: String,
    revision: Option<String>,
    scanner: Option<Scanner>,
    set: Option<String>,
    source: Option<String>,
    versions: Option<String>,
}

impl ExceptionEntry {
    fn build(self, line: usize) -> Result<Accepted, SecurityProblem> {
        let Self {
            advisory,
            expires,
            package,
            path,
            reason,
            revision,
            scanner,
            set,
            source,
            versions,
        } = self;
        match (advisory, versions, source, revision) {
            (Some(advisory), Some(versions), None, None) => {
                let target = match (set, path, scanner) {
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
                Ok(Accepted::Advisory(RiskException {
                    advisory,
                    expires,
                    line,
                    package,
                    reason,
                    target,
                    versions,
                }))
            }
            (None, None, Some(source), revision) => match (set, path, scanner) {
                (Some(set), None, None) => Ok(Accepted::Package(PackageException {
                    expires,
                    line,
                    reason,
                    target: PackageTarget {
                        package,
                        revision,
                        set,
                        source,
                    },
                })),
                _ => Err(entry_error(
                    line,
                    "[[exception]] with `source` needs `set`, without `path` or `scanner`",
                )),
            },
            _ => Err(entry_error(
                line,
                "[[exception]] needs either `advisory` and `versions`, or `source` with an optional `revision`",
            )),
        }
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
            source,
            revision,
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

#[inline]
pub fn validate_package(exception: &PackageException, today: &str) -> Result<(), ExceptionProblem> {
    let reason = ("reason", exception.reason.as_str());
    for (field, value) in exception.target.fields().into_iter().chain([reason]) {
        if value.trim().is_empty() {
            return Err(ExceptionProblem::MissingField { field });
        }
    }
    check_expiry(&exception.expires, today)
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
    let mut exceptions = Vec::new();
    let mut packages = Vec::new();
    for entry in file.exception {
        let line = line_at(text, entry.span().start);
        match entry.into_inner().build(line)? {
            Accepted::Advisory(exception) => exceptions.push(exception),
            Accepted::Package(exception) => packages.push(exception),
        }
    }
    Ok(SecurityPolicy {
        exceptions,
        fail_on: file.fail_on.unwrap_or(base),
        packages,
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
    })
}

#[cfg(test)]
#[path = "exception_tests.rs"]
mod exception_tests;
