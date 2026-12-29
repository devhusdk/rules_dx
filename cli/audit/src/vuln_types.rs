use core::fmt;

use serde::{Deserialize, Serialize};

use crate::vuln_address::{UNREADABLE, exact_address, without_query};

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
    UnnamedRegistry,
    Url(String),
}

impl PackageSource {
    #[inline]
    #[must_use]
    pub fn acceptable_address(&self) -> Option<String> {
        match *self {
            Self::Archive(ref path) | Self::Directory(ref path) => Some(path.clone()),
            Self::Git(ref url) if url.is_empty() => Some("a Git revision".to_owned()),
            Self::Git(ref url) | Self::PrivateRegistry(ref url) | Self::Url(ref url) => {
                exact_address(url)
            }
            Self::Registry => Some("its public registry".to_owned()),
            Self::UnnamedRegistry => Some("a registry that the lock file does not name".to_owned()),
        }
    }

    #[inline]
    #[must_use]
    pub fn address(&self) -> String {
        self.acceptable_address()
            .unwrap_or_else(|| UNREADABLE.to_owned())
    }

    #[must_use]
    pub(crate) fn without_query(&self) -> Self {
        match *self {
            Self::Git(ref url) => Self::Git(without_query(url).to_owned()),
            Self::PrivateRegistry(ref url) => Self::PrivateRegistry(without_query(url).to_owned()),
            Self::Url(ref url) => Self::Url(without_query(url).to_owned()),
            Self::Archive(_) | Self::Directory(_) | Self::Registry | Self::UnnamedRegistry => {
                self.clone()
            }
        }
    }
}

impl fmt::Display for PackageSource {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match *self {
            Self::Archive(_) => "the archive ",
            Self::Directory(_) => "the directory ",
            Self::Git(ref url) if url.is_empty() => "",
            Self::Git(_) => "the Git repository ",
            Self::PrivateRegistry(_) => "the private registry ",
            Self::Registry | Self::UnnamedRegistry => "",
            Self::Url(_) => "the URL ",
        };
        write!(f, "{kind}{}", self.address())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LockedPackage {
    #[serde(default)]
    pub license: Option<String>,
    pub location: Option<String>,
    pub name: String,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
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
            license: None,
            location: None,
            name: name.into(),
            platform: None,
            revision: None,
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
    #[serde(default)]
    pub aliases: Vec<String>,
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
    pub aliases: Vec<String>,
    pub fixed: Vec<String>,
    pub kind: AdvisoryKind,
    pub level: &'static str,
    pub package: String,
    pub set: String,
    pub severity: String,
    pub version: String,
}

impl VulnFinding {
    #[must_use]
    #[inline]
    pub fn is_named(&self, id: &str) -> bool {
        self.advisory == id || self.aliases.iter().any(|alias| alias == id)
    }

    fn ids(&self) -> impl Iterator<Item = &str> {
        core::iter::once(self.advisory.as_str()).chain(self.aliases.iter().map(String::as_str))
    }

    pub(crate) fn same_vulnerability(&self, other: &Self) -> bool {
        self.set == other.set
            && self.package == other.package
            && self.version == other.version
            && self.kind == other.kind
            && other.ids().any(|id| self.is_named(id))
    }

    pub(crate) fn absorb(&mut self, other: Self) {
        let unrated = |severity: &str| severity == UNKNOWN_SEVERITY;
        let graver = level_rank(other.level) > level_rank(self.level);
        if !unrated(&other.severity) && (unrated(&self.severity) || graver) {
            self.severity = other.severity;
            self.level = other.level;
        }
        for id in core::iter::once(other.advisory).chain(other.aliases) {
            if !self.is_named(&id) {
                self.aliases.push(id);
            }
        }
        self.aliases.sort();
        for version in other.fixed {
            if !self.fixed.contains(&version) {
                self.fixed.push(version);
            }
        }
    }
}

fn level_rank(level: &str) -> u8 {
    match level {
        "info" => 0,
        "warning" => 1,
        _ => 2,
    }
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
    pub revision: Option<String>,
    pub set: String,
}

impl fmt::Display for Unassessed {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.reason)?;
        match self.revision {
            Some(ref revision) => write!(f, " at {revision}"),
            None => Ok(()),
        }
    }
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
