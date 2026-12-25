use serde::{Deserialize, Serialize};

pub(crate) const REASON_GIT: &str = "unsupported git revision";
pub(crate) const REASON_PRIVATE: &str = "unidentified private package";
pub(crate) const REASON_VERSION_SYNTAX: &str = "unsupported version syntax";

pub(crate) const UNKNOWN_SEVERITY: &str = "unknown";

pub const VULN_RULE_PREFIX: &str = "vuln";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub is_git: bool,
    pub is_private: bool,
    pub location: Option<String>,
    pub name: String,
    #[serde(default)]
    pub platform: Option<String>,
    pub set: String,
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
            is_git: false,
            is_private: false,
            location: None,
            name: name.into(),
            platform: None,
            set: set.into(),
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unassessed {
    pub package: String,
    pub reason: &'static str,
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
