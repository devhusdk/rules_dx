use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub set: String,
    pub is_git: bool,
    pub is_private: bool,
    pub location: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
}

impl LockedPackage {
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
pub enum AdvisoryKind {
    #[default]
    Vulnerability,
    Unsound,
    Unmaintained,
    Notice,
    Yanked,
}

impl AdvisoryKind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            AdvisoryKind::Vulnerability => "vulnerability",
            AdvisoryKind::Unsound => "unsound",
            AdvisoryKind::Unmaintained => "unmaintained",
            AdvisoryKind::Notice => "notice",
            AdvisoryKind::Yanked => "yanked",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Advisory {
    pub id: String,
    pub package: String,
    pub versions: String,
    pub severity: String,
    pub fixed: Vec<String>,
    pub set: String,
    #[serde(default)]
    pub kind: AdvisoryKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VulnFinding {
    pub advisory: String,
    pub package: String,
    pub version: String,
    pub set: String,
    pub severity: String,
    pub level: &'static str,
    pub fixed: Vec<String>,
    pub kind: AdvisoryKind,
}

pub(crate) const REASON_GIT: &str = "unsupported git revision";
pub(crate) const REASON_PRIVATE: &str = "unidentified private package";
pub(crate) const REASON_VERSION_SYNTAX: &str = "unsupported version syntax";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VersionScope {
    Affected,
    Unaffected,
    Incomplete,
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unassessed {
    pub package: String,
    pub set: String,
    pub reason: &'static str,
}

pub(crate) const UNKNOWN_SEVERITY: &str = "unknown";

pub const VULN_RULE_PREFIX: &str = "vuln";

#[must_use]
pub(crate) fn normalize_level(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "medium" | "low" | "moderate" | "warning" => "warning",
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
