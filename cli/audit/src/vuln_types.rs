use serde::{Deserialize, Serialize};

pub(in crate) const REASON_GIT: &str = "unsupported git revision";
pub(in crate) const REASON_PRIVATE: &str = "unidentified private package";
pub(in crate) const REASON_VERSION_SYNTAX: &str = "unsupported version syntax";

pub(in crate) const UNKNOWN_SEVERITY: &str = "unknown";

/// The vuln rule prefix.
pub const VULN_RULE_PREFIX: &str = "vuln";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// The locked package type.
pub struct LockedPackage {
    /// The name.
    pub name: String,
    /// The version.
    pub version: String,
    /// The set.
    pub set: String,
    /// The is git.
    pub is_git: bool,
    /// The is private.
    pub is_private: bool,
    /// The location.
    pub location: Option<String>,
    #[serde(default)]
    /// The platform.
    pub platform: Option<String>,
}

impl LockedPackage {
    /// Creates a new value.
    #[inline]
    pub fn new(
        set: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            set: set.into(),
            is_git: false,
            is_private: false,
            location: None,
            platform: None,
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
/// The advisory kind enum.
pub enum AdvisoryKind {
    /// The notice variant.
    Notice,
    /// The unmaintained variant.
    Unmaintained,
    /// The unsound variant.
    Unsound,
    #[default]
    /// The vulnerability variant.
    Vulnerability,
    /// The yanked variant.
    Yanked,
}

impl AdvisoryKind {
    #[must_use]
    /// Name.
    #[inline]
    pub fn name(self) -> &'static str {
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
/// The advisory type.
#[non_exhaustive]
pub struct Advisory {
    /// The id.
    pub id: String,
    /// The package.
    pub package: String,
    /// The versions.
    pub versions: String,
    /// The severity.
    pub severity: String,
    /// The fixed.
    pub fixed: Vec<String>,
    /// The set.
    pub set: String,
    #[serde(default)]
    /// The kind.
    pub kind: AdvisoryKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The vuln finding type.
#[non_exhaustive]
pub struct VulnFinding {
    /// The advisory.
    pub advisory: String,
    /// The fixed.
    pub fixed: Vec<String>,
    /// The kind.
    pub kind: AdvisoryKind,
    /// The level.
    pub level: &'static str,
    /// The package.
    pub package: String,
    /// The set.
    pub set: String,
    /// The severity.
    pub severity: String,
    /// The version.
    pub version: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate) enum VersionScope {
    Affected,
    Incomplete,
    Unaffected,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The unassessed type.
pub struct Unassessed {
    /// The package.
    pub package: String,
    /// The reason.
    pub reason: &'static str,
    /// The set.
    pub set: String,
}

pub(in crate) fn any_scope(outcomes: impl IntoIterator<Item = VersionScope>) -> VersionScope {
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
pub(in crate) fn normalize_level(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "medium" | "low" | "moderate" | "warning" => "warning",
        _ => "error",
    }
}

#[must_use]
pub(in crate) fn canonical_severity(severity: &str) -> String {
    let trimmed = severity.trim();
    if trimmed.is_empty() {
        UNKNOWN_SEVERITY.to_owned()
    } else {
        trimmed.to_owned()
    }
}
