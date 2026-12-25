use core::fmt;

use serde::{Deserialize, Serialize};

pub(crate) const UNKNOWN_SEVERITY: &str = "unknown";

pub const VULN_RULE_PREFIX: &str = "vuln";

#[derive(Clone, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum PackageSource {
    Archive(String),
    Directory(String),
    Git(String),
    PrivateRegistry(String),
    #[default]
    Registry,
    Url(String),
}

impl fmt::Display for PackageSource {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Archive(ref path) => write!(f, "the archive {path}"),
            Self::Directory(ref path) => write!(f, "the directory {path}"),
            Self::Git(ref url) if url.is_empty() => f.write_str("a Git revision"),
            Self::Git(ref url) => write!(f, "the Git repository {}", bare_url(url)),
            Self::PrivateRegistry(ref url) => {
                write!(f, "the private registry {}", bare_url(url))
            }
            Self::Registry => f.write_str("its public registry"),
            Self::Url(ref url) => write!(f, "the URL {}", bare_url(url)),
        }
    }
}

#[must_use]
pub(crate) fn bare_url(url: &str) -> String {
    let plain = url.split(['#', '?']).next().unwrap_or(url);
    let without_user = |text: &str| {
        text.rsplit_once('@')
            .map_or_else(|| text.to_owned(), |(_, host)| host.to_owned())
    };
    let Some((scheme, rest)) = plain.split_once("://") else {
        return without_user(plain);
    };
    match rest.split_once('/') {
        Some((authority, path)) => format!("{scheme}://{}/{path}", without_user(authority)),
        None => format!("{scheme}://{}", without_user(rest)),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub location: Option<String>,
    pub name: String,
    #[serde(default)]
    pub platform: Option<String>,
    pub set: String,
    #[serde(default)]
    pub source: PackageSource,
    pub version: String,
}

impl LockedPackage {
    #[inline]
    pub fn new(
        set: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> Self {
        Self {
            location: None,
            name: name.into(),
            platform: None,
            set: set.into(),
            source: PackageSource::Registry,
            version: version.into(),
        }
    }

    #[inline]
    #[must_use]
    pub fn displayed_version(&self) -> String {
        match self.platform {
            Some(ref platform) => format!("{}-{platform}", self.version),
            None => self.version.clone(),
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum AdvisoryKind {
    Notice,
    Unmaintained,
    Unsound,
    #[default]
    Vulnerability,
    Yanked,
}

impl AdvisoryKind {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Vulnerability => "vulnerability",
            Self::Unsound => "unsound",
            Self::Unmaintained => "unmaintained",
            Self::Notice => "notice",
            Self::Yanked => "yanked",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Advisory {
    pub fixed: Vec<String>,
    pub id: String,
    #[serde(default)]
    pub kind: AdvisoryKind,
    pub package: String,
    pub set: String,
    pub severity: String,
    pub versions: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VulnFinding {
    pub advisory: String,
    pub fixed: Vec<String>,
    pub kind: AdvisoryKind,
    pub level: &'static str,
    pub package: String,
    pub set: String,
    pub severity: String,
    pub version: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VersionScope {
    Affected,
    Incomplete,
    Unaffected,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum UnassessedReason {
    Source(PackageSource),
    VersionSyntax,
}

impl fmt::Display for UnassessedReason {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Source(ref source) => write!(f, "comes from {source}"),
            Self::VersionSyntax => f.write_str("has an unsupported version syntax"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unassessed {
    pub package: String,
    pub reason: UnassessedReason,
    pub set: String,
}

pub(crate) fn any_scope(outcomes: impl IntoIterator<Item = VersionScope>) -> VersionScope {
    let mut result = VersionScope::Unaffected;
    for outcome in outcomes {
        match outcome {
            VersionScope::Affected => return VersionScope::Affected,
            VersionScope::Incomplete => result = VersionScope::Incomplete,
            VersionScope::Unaffected => {}
        }
    }
    result
}

#[must_use]
#[inline]
pub fn normalize_level(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "medium" | "moderate" | "warning" => "warning",
        "low" => "info",
        _ => "error",
    }
}

#[must_use]
pub(crate) fn canonical_severity(severity: &str) -> String {
    let trimmed = severity.trim();
    if trimmed.is_empty() {
        UNKNOWN_SEVERITY.to_owned()
    } else {
        trimmed.to_owned()
    }
}
