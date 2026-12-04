use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::Deserialize;

use crate::base::base_text;
use crate::exception::{ExceptionProblem, check_expiry, line_of, toml_message};
use crate::license_expr::Tier;
use crate::vuln;
use dx_config::conventions;
use dx_config::conventions::ConventionProblem;
use dx_config::conventions::pattern_covers;
use toml::de;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// The policy tables type.
#[non_exhaustive]
pub struct PolicyTables {
    /// The allow.
    pub allow: BTreeSet<String>,
    /// The blocked.
    pub blocked: BTreeSet<String>,
    /// The deny.
    pub deny: BTreeSet<String>,
    /// The review.
    pub review: BTreeSet<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The set adjustment type.
#[non_exhaustive]
pub struct SetAdjustment {
    /// The review.
    pub review: BTreeSet<String>,
    /// The set.
    pub set: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The distribution type.
#[non_exhaustive]
pub struct Distribution {
    #[serde(default)]
    /// The internal.
    pub internal: BTreeSet<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The policy problem enum.
pub enum PolicyProblem {
    #[error("license {identity:?} is listed in more than one policy list")]
    /// The multi listed variant.
    MultiListed {
        /// The identity.
        identity: String,
    },
    #[error("license {identity:?} for set {set:?} conflicts with the global policy table")]
    /// The set conflict variant.
    SetConflict {
        /// The set.
        set: String,
        /// The identity.
        identity: String,
    },
    #[error("invalid license.toml: {message}")]
    /// The invalid licenses toml variant.
    InvalidLicensesToml {
        /// The message.
        message: String,
    },
    #[error("license exception invalid: {0}")]
    /// The exception variant.
    Exception(
        /// The exception value.
        #[from]
        ExceptionProblem,
    ),
    #[error(
        "license exception for {license} on {package} matches no finding; remove it explicitly"
    )]
    /// The exception obsolete variant.
    ExceptionObsolete {
        /// The license.
        license: String,
        /// The package.
        package: String,
    },
    #[error("license exception missing {field}")]
    /// The exception missing field variant.
    ExceptionMissingField {
        /// The field.
        field: &'static str,
    },
    #[error("inventory text for package {package:?} is invalid: {message}")]
    /// The inventory text variant.
    InventoryText {
        /// The package.
        package: String,
        /// The message.
        message: String,
    },
}

impl PolicyTables {
    /// Validate.
    #[inline]
    pub fn validate(&self) -> Result<(), PolicyProblem> {
        let mut seen: BTreeMap<&str, ()> = BTreeMap::new();
        for identity in self
            .blocked
            .iter()
            .chain(self.allow.iter())
            .chain(self.review.iter())
            .chain(self.deny.iter())
        {
            if seen.insert(identity.as_str(), ()).is_some() {
                return Err(PolicyProblem::MultiListed {
                    identity: identity.clone(),
                });
            }
        }
        Ok(())
    }

    /// Validate set.
    #[inline]
    pub fn validate_set(&self, adjustment: &SetAdjustment) -> Result<(), PolicyProblem> {
        for identity in &adjustment.review {
            if self.blocked.contains(identity)
                || self.allow.contains(identity)
                || self.review.contains(identity)
                || self.deny.contains(identity)
            {
                return Err(PolicyProblem::SetConflict {
                    set: adjustment.set.clone(),
                    identity: identity.clone(),
                });
            }
        }
        Ok(())
    }
}

impl Distribution {
    #[must_use]
    /// Tier of.
    #[inline]
    pub fn tier_of(&self, label: &str) -> Tier {
        if self
            .internal
            .iter()
            .any(|entry| pattern_covers(entry, label))
        {
            Tier::Internal
        } else {
            Tier::Distributed
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The license exception type.
#[non_exhaustive]
pub struct LicenseException {
    /// The package.
    pub package: String,
    /// The set.
    pub set: String,
    /// The license.
    pub license: String,
    /// The versions.
    pub versions: String,
    /// The reason.
    pub reason: String,
    /// The expires.
    pub expires: String,
    #[serde(skip)]
    /// The line.
    pub line: usize,
}

impl LicenseException {
    #[must_use]
    /// Entry label.
    #[inline]
    pub fn entry_label(&self) -> String {
        use crate::exception::or_unknown;
        format!(
            "{} for {} in {}",
            or_unknown(&self.license),
            or_unknown(&self.package),
            or_unknown(&self.set)
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The license finding type.
pub struct LicenseFinding {
    /// The license.
    pub license: String,
    /// The package.
    pub package: String,
    /// The set.
    pub set: String,
    /// The version.
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The license inventory type.
pub struct LicenseInventory {
    /// The package.
    pub package: String,
    /// The set.
    pub set: String,
    /// The license.
    pub license: String,
    /// The versions.
    pub versions: String,
    #[serde(default)]
    /// The text present.
    pub text_present: bool,
    #[serde(default)]
    /// The copyright.
    pub copyright: Vec<String>,
    #[serde(default)]
    /// The texts.
    pub texts: Vec<InventoryText>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
/// The inventory text type.
pub struct InventoryText {
    /// The url.
    pub url: String,
    /// The sha256.
    pub sha256: String,
}

impl InventoryText {
    #[must_use]
    /// File name.
    #[inline]
    pub fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or_default()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The license policy type.
pub struct LicensePolicy {
    /// The distribution.
    pub distribution: Distribution,
    /// The exceptions.
    pub exceptions: Vec<LicenseException>,
    /// The inventory.
    pub inventory: Vec<LicenseInventory>,
    /// The sets.
    pub sets: Vec<SetAdjustment>,
    /// The tables.
    pub tables: PolicyTables,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate) struct LicensesFile {
    #[expect(
        dead_code,
        reason = "`parse_file` checks it before the rest of the file"
    )]
    schema_version: u32,
    #[serde(default)]
    policy: PolicyFile,
    #[serde(default)]
    distribution: Option<Distribution>,
    #[serde(default)]
    #[schemars(with = "Vec<LicenseException>")]
    exception: Vec<toml::Spanned<LicenseException>>,
    #[serde(default)]
    inventory: Vec<LicenseInventory>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate) struct PolicyFile {
    #[serde(default)]
    blocked: Option<Vec<String>>,
    #[serde(default)]
    distributed: PolicyLists,
    #[serde(default)]
    sets: BTreeMap<String, SetReview>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate) struct PolicyLists {
    #[serde(default)]
    allow: Option<Vec<String>>,
    #[serde(default)]
    review: Option<Vec<String>>,
    #[serde(default)]
    deny: Option<Vec<String>>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate) struct SetReview {
    #[serde(default)]
    review: Vec<String>,
}

#[cfg(test)]
impl LicenseException {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            package,
            set,
            license,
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
impl LicenseInventory {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            package,
            set,
            license,
            versions,
            text_present,
            copyright,
            texts
        })
    }
}

#[cfg(test)]
impl Distribution {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self { internal })
    }
}

#[cfg(test)]
impl LicensesFile {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            schema_version,
            policy,
            distribution,
            exception,
            inventory
        })
    }
}

#[cfg(test)]
impl PolicyFile {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            blocked,
            distributed,
            sets
        })
    }
}

#[cfg(test)]
impl PolicyLists {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            allow,
            review,
            deny
        })
    }
}

#[cfg(test)]
impl SetReview {
    pub(in crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self { review })
    }
}

/// Validate license exception.
#[inline]
pub fn validate_license_exception(
    exception: &LicenseException,
    today: &str,
) -> Result<(), PolicyProblem> {
    for (field, value) in [
        ("package", exception.package.as_str()),
        ("set", exception.set.as_str()),
        ("license", exception.license.as_str()),
        ("versions", exception.versions.as_str()),
        ("reason", exception.reason.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(PolicyProblem::ExceptionMissingField { field });
        }
    }
    check_expiry(&exception.expires, today)?;
    Ok(())
}

#[must_use]
/// License exception covers.
#[inline]
pub fn license_exception_covers(exception: &LicenseException, finding: &LicenseFinding) -> bool {
    if exception.set != finding.set
        || !vuln::same_package(&finding.set, &exception.package, &finding.package)
        || exception.license != finding.license
    {
        return false;
    }
    vuln::version_affected(&exception.set, &exception.versions, &finding.version)
}

#[must_use]
pub(in crate) fn is_obsolete(exception: &LicenseException, findings: &[LicenseFinding]) -> bool {
    !findings.iter().any(|finding| {
        vuln::same_package(&finding.set, &exception.package, &finding.package)
            && finding.set == exception.set
            && finding.license == exception.license
    })
}

/// Check applies.
#[inline]
pub fn check_applies(
    exception: &LicenseException,
    findings: &[LicenseFinding],
) -> Result<(), PolicyProblem> {
    if is_obsolete(exception, findings) {
        return Err(PolicyProblem::ExceptionObsolete {
            license: exception.license.clone(),
            package: exception.package.clone(),
        });
    }
    Ok(())
}

/// Validate license inventory.
#[inline]
pub fn validate_license_inventory(entry: &LicenseInventory) -> Result<(), PolicyProblem> {
    if entry.package.trim().is_empty() {
        return Err(PolicyProblem::ExceptionMissingField {
            field: "inventory.package",
        });
    }
    if entry.set.trim().is_empty() {
        return Err(PolicyProblem::ExceptionMissingField {
            field: "inventory.set",
        });
    }
    if entry.license.trim().is_empty() {
        return Err(PolicyProblem::ExceptionMissingField {
            field: "inventory.license",
        });
    }
    if entry.versions.trim().is_empty() {
        return Err(PolicyProblem::ExceptionMissingField {
            field: "inventory.versions",
        });
    }
    let problem = |message: String| PolicyProblem::InventoryText {
        package: entry.package.clone(),
        message,
    };
    if entry.texts.is_empty() && !entry.copyright.is_empty() {
        return Err(problem(
            "copyright needs at least one texts entry".to_owned(),
        ));
    }
    for text in &entry.texts {
        let named = text
            .url
            .strip_prefix("https://")
            .is_some_and(|rest| rest.contains('/') && !text.file_name().is_empty());
        if !named {
            return Err(problem(format!(
                "url {:?} must be https:// and end in a file name",
                text.url
            )));
        }
        if !dx_digest::is_lower_hex(&text.sha256, 32) {
            return Err(problem(format!(
                "sha256 of {} must be 64 lowercase hex characters",
                text.url
            )));
        }
    }
    Ok(())
}

fn parse_file(text: &str) -> Result<LicensesFile, PolicyProblem> {
    let invalid = |message: String| PolicyProblem::InvalidLicensesToml { message };
    let table: toml::Table = text.parse().map_err(|error: de::Error| {
        invalid(toml_message(text, &error, error.message().to_owned()))
    })?;
    conventions::check_schema_version(table.get("schema_version"))
        .map_err(|problem| invalid(problem.to_string()))?;
    toml::from_str(text)
        .map_err(|error: de::Error| invalid(toml_message(text, &error, error.message().to_owned())))
}

/// Load licenses.
#[inline]
pub fn load_licenses(text: Option<&str>) -> Result<LicensePolicy, PolicyProblem> {
    let base_text = base_text("licenses").ok_or_else(|| PolicyProblem::InvalidLicensesToml {
        message: "the licenses base is missing".to_owned(),
    })?;
    let base = parse_file(base_text)?;
    match text.filter(|body| !body.trim().is_empty()) {
        Some(text) => build_policy(text, parse_file(text)?, base),
        None => build_policy("", LicensesFile::default(), base),
    }
}

fn build_policy(
    text: &str,
    file: LicensesFile,
    base: LicensesFile,
) -> Result<LicensePolicy, PolicyProblem> {
    let list = |own: Option<Vec<String>>, inherited: Option<Vec<String>>| -> BTreeSet<String> {
        own.or(inherited).unwrap_or_default().into_iter().collect()
    };
    let mut sets = base.policy.sets;
    sets.extend(file.policy.sets);
    let policy = LicensePolicy {
        tables: PolicyTables {
            blocked: list(file.policy.blocked, base.policy.blocked),
            allow: list(file.policy.distributed.allow, base.policy.distributed.allow),
            review: list(
                file.policy.distributed.review,
                base.policy.distributed.review,
            ),
            deny: list(file.policy.distributed.deny, base.policy.distributed.deny),
        },
        sets: sets
            .into_iter()
            .map(|(set, adjustment)| SetAdjustment {
                set,
                review: adjustment.review.into_iter().collect(),
            })
            .collect(),
        distribution: file.distribution.or(base.distribution).unwrap_or_default(),
        exceptions: file
            .exception
            .into_iter()
            .map(|entry| {
                let line = line_of(text, entry.span().start);
                LicenseException {
                    line,
                    ..entry.into_inner()
                }
            })
            .collect(),
        inventory: file.inventory,
    };
    if let Some(bad) = policy
        .distribution
        .internal
        .iter()
        .find(|entry| !conventions::is_valid_pattern(entry))
    {
        let problem = ConventionProblem::BadPattern { value: bad.clone() };
        return Err(PolicyProblem::InvalidLicensesToml {
            message: format!("[distribution] internal: {problem}"),
        });
    }
    policy.tables.validate()?;
    for adjustment in &policy.sets {
        policy.tables.validate_set(adjustment)?;
    }
    for entry in &policy.inventory {
        validate_license_inventory(entry)?;
    }
    Ok(policy)
}

#[cfg(test)]
#[path = "license_policy_tests.rs"]
mod license_policy_tests;
