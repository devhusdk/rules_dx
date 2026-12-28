use alloc::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::Deserialize;

use crate::base::{base_text, permissive_ids};
use crate::exception::{ExceptionProblem, check_expiry, toml_line, toml_message};
use crate::license_expr::Tier;
use crate::vuln;
use dx_error::line_at;
use dx_path::pattern::{is_valid_pattern, pattern_covers};
use toml::de;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct PolicyTables {
    pub allow: BTreeSet<String>,
    pub blocked: BTreeSet<String>,
    pub deny: BTreeSet<String>,
    pub permissive: BTreeSet<String>,
    pub review: BTreeSet<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct FamilyAdjustment {
    pub family: String,
    pub review: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Distribution {
    #[serde(default)]
    pub internal: BTreeSet<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum PolicyProblem {
    #[error("license exception invalid: {0}")]
    Exception(#[from] ExceptionProblem),
    #[error("license exception missing {field}")]
    ExceptionMissingField { field: &'static str },
    #[error(
        "license exception for {license} on {package} matches no finding; remove it explicitly"
    )]
    ExceptionObsolete { license: String, package: String },
    #[error("invalid license.toml: {message}")]
    InvalidLicensesToml {
        line: Option<usize>,
        message: String,
    },
    #[error("inventory text for package {package:?} is invalid: {message}")]
    InventoryText { message: String, package: String },
    #[error("license {identity:?} is listed in more than one policy list")]
    MultiListed { identity: String },
    #[error("license {identity:?} for family {family:?} conflicts with the global policy table")]
    FamilyConflict { identity: String, family: String },
}

impl PolicyTables {
    #[inline]
    pub fn validate(&self) -> Result<(), PolicyProblem> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for identity in self
            .blocked
            .iter()
            .chain(self.allow.iter())
            .chain(self.review.iter())
            .chain(self.deny.iter())
        {
            if !seen.insert(identity.as_str()) {
                return Err(PolicyProblem::MultiListed {
                    identity: identity.clone(),
                });
            }
        }
        Ok(())
    }

    #[inline]
    pub fn validate_family(&self, adjustment: &FamilyAdjustment) -> Result<(), PolicyProblem> {
        for identity in &adjustment.review {
            if self.blocked.contains(identity)
                || self.allow.contains(identity)
                || self.review.contains(identity)
                || self.deny.contains(identity)
            {
                return Err(PolicyProblem::FamilyConflict {
                    identity: identity.clone(),
                    family: adjustment.family.clone(),
                });
            }
        }
        Ok(())
    }
}

impl Distribution {
    #[must_use]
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
#[non_exhaustive]
pub struct LicenseException {
    pub expires: String,
    pub license: String,
    #[serde(skip)]
    pub line: usize,
    pub package: String,
    pub reason: String,
    pub family: String,
    pub versions: String,
}

impl LicenseException {
    #[must_use]
    #[inline]
    pub fn entry_label(&self) -> String {
        use crate::exception::or_unknown;
        format!(
            "{} for {} in {}",
            or_unknown(&self.license),
            or_unknown(&self.package),
            or_unknown(&self.family)
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LicenseFinding {
    pub license: String,
    pub package: String,
    pub family: String,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LicenseInventory {
    #[serde(default)]
    pub copyright: Vec<String>,
    pub license: String,
    pub package: String,
    pub family: String,
    #[serde(default)]
    pub text_present: bool,
    #[serde(default)]
    pub texts: Vec<InventoryText>,
    pub versions: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InventoryText {
    #[serde(default)]
    pub member: Option<String>,
    #[serde(default = "redistributable_by_default")]
    pub redistributable: bool,
    pub sha256: String,
    #[serde(default)]
    pub text_sha256: Option<String>,
    pub url: String,
}

const fn redistributable_by_default() -> bool {
    true
}

fn last_segment(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

impl InventoryText {
    #[must_use]
    #[inline]
    pub fn file_name(&self) -> &str {
        last_segment(self.member.as_deref().unwrap_or(&self.url))
    }

    #[must_use]
    #[inline]
    pub fn text_sha256(&self) -> &str {
        self.text_sha256.as_deref().unwrap_or(&self.sha256)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LicensePolicy {
    pub distribution: Distribution,
    pub exceptions: Vec<LicenseException>,
    pub inventory: Vec<LicenseInventory>,
    pub families: Vec<FamilyAdjustment>,
    pub tables: PolicyTables,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LicensesFile {
    #[serde(default)]
    distribution: Option<Distribution>,
    #[serde(default)]
    #[schemars(with = "Vec<LicenseException>")]
    exception: Vec<toml::Spanned<LicenseException>>,
    #[serde(default)]
    inventory: Vec<LicenseInventory>,
    #[serde(default)]
    policy: PolicyFile,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PolicyFile {
    #[serde(default)]
    blocked: Option<Vec<String>>,
    #[serde(default)]
    distributed: PolicyLists,
    #[serde(default)]
    families: BTreeMap<String, FamilyReview>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PolicyLists {
    #[serde(default)]
    allow: Option<Vec<String>>,
    #[serde(default)]
    deny: Option<Vec<String>>,
    #[serde(default)]
    review: Option<Vec<String>>,
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FamilyReview {
    #[serde(default)]
    review: Vec<String>,
}

#[cfg(test)]
impl LicenseException {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            expires,
            license,
            line,
            package,
            reason,
            family,
            versions
        })
        .into_iter()
        .filter(|key| *key != "line")
        .collect()
    }
}

#[cfg(test)]
impl LicenseInventory {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            copyright,
            license,
            package,
            family,
            text_present,
            texts,
            versions
        })
    }
}

#[cfg(test)]
impl Distribution {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self { internal })
    }
}

#[cfg(test)]
impl LicensesFile {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            distribution,
            exception,
            inventory,
            policy
        })
    }
}

#[cfg(test)]
impl PolicyFile {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            blocked,
            distributed,
            families
        })
    }
}

#[cfg(test)]
impl PolicyLists {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self {
            allow,
            deny,
            review
        })
    }
}

#[cfg(test)]
impl FamilyReview {
    pub(crate) fn key_names() -> Vec<&'static str> {
        key_names!(Self { review })
    }
}

#[inline]
pub fn validate_license_exception(
    exception: &LicenseException,
    today: &str,
) -> Result<(), PolicyProblem> {
    for (field, value) in [
        ("package", exception.package.as_str()),
        ("family", exception.family.as_str()),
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
#[inline]
pub fn license_exception_covers(exception: &LicenseException, finding: &LicenseFinding) -> bool {
    if exception.family != finding.family
        || !vuln::same_package(&finding.family, &exception.package, &finding.package)
        || exception.license != finding.license
    {
        return false;
    }
    vuln::version_affected(&exception.family, &exception.versions, &finding.version)
}

#[must_use]
pub(crate) fn is_obsolete(exception: &LicenseException, findings: &[LicenseFinding]) -> bool {
    !findings.iter().any(|finding| {
        vuln::same_package(&finding.family, &exception.package, &finding.package)
            && finding.family == exception.family
            && finding.license == exception.license
    })
}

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

#[inline]
pub fn validate_license_inventory(entry: &LicenseInventory) -> Result<(), PolicyProblem> {
    if entry.package.trim().is_empty() {
        return Err(PolicyProblem::ExceptionMissingField {
            field: "inventory.package",
        });
    }
    if entry.family.trim().is_empty() {
        return Err(PolicyProblem::ExceptionMissingField {
            field: "inventory.family",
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
        message,
        package: entry.package.clone(),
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
            .is_some_and(|rest| rest.contains('/') && !last_segment(rest).is_empty());
        if !named {
            return Err(problem(format!(
                "url {:?} must be https:// and end in a file name",
                text.url
            )));
        }
        if text.member.is_some() != text.text_sha256.is_some() {
            return Err(problem(format!(
                "{} needs member and text_sha256 together",
                text.url
            )));
        }
        if text.file_name().is_empty() {
            return Err(problem(format!(
                "member of {} must end in a file name",
                text.url
            )));
        }
        for (key, digest) in [
            ("sha256", text.sha256.as_str()),
            ("text_sha256", text.text_sha256()),
        ] {
            if !dx_digest::is_lower_hex(digest, 32) {
                return Err(problem(format!(
                    "{key} of {} must be 64 lowercase hex characters",
                    text.url
                )));
            }
        }
    }
    Ok(())
}

fn parse_file(text: &str) -> Result<LicensesFile, PolicyProblem> {
    toml::from_str(text).map_err(|error: de::Error| {
        let line = toml_line(text, &error);
        PolicyProblem::InvalidLicensesToml {
            line,
            message: toml_message(line, error.message()),
        }
    })
}

#[inline]
pub fn load_licenses(text: Option<&str>) -> Result<LicensePolicy, PolicyProblem> {
    let base_text = base_text("licenses").ok_or_else(|| PolicyProblem::InvalidLicensesToml {
        line: None,
        message: "the licenses base is missing".to_owned(),
    })?;
    let base = parse_file(base_text)?;
    let permissive = permissive_ids().map_err(|error| PolicyProblem::InvalidLicensesToml {
        line: None,
        message: format!("the permissive license list does not parse: {error}"),
    })?;
    match text.filter(|body| !body.trim().is_empty()) {
        Some(found) => build_policy(found, parse_file(found)?, base, permissive),
        None => build_policy("", LicensesFile::default(), base, permissive),
    }
}

fn build_policy(
    text: &str,
    file: LicensesFile,
    base: LicensesFile,
    permissive: BTreeSet<String>,
) -> Result<LicensePolicy, PolicyProblem> {
    let list = |own: Option<Vec<String>>, inherited: Option<Vec<String>>| -> BTreeSet<String> {
        own.or(inherited).unwrap_or_default().into_iter().collect()
    };
    let mut families = base.policy.families;
    families.extend(file.policy.families);
    let permissive = match file.policy.distributed.allow {
        Some(_) => BTreeSet::new(),
        None => permissive,
    };
    let policy = LicensePolicy {
        distribution: file.distribution.or(base.distribution).unwrap_or_default(),
        exceptions: file
            .exception
            .into_iter()
            .map(|entry| {
                let line = line_at(text, entry.span().start);
                LicenseException {
                    line,
                    ..entry.into_inner()
                }
            })
            .collect(),
        inventory: file.inventory,
        families: families
            .into_iter()
            .map(|(family, adjustment)| FamilyAdjustment {
                review: adjustment.review.into_iter().collect(),
                family,
            })
            .collect(),
        tables: PolicyTables {
            allow: list(file.policy.distributed.allow, base.policy.distributed.allow),
            blocked: list(file.policy.blocked, base.policy.blocked),
            deny: list(file.policy.distributed.deny, base.policy.distributed.deny),
            permissive,
            review: list(
                file.policy.distributed.review,
                base.policy.distributed.review,
            ),
        },
    };
    if let Some(bad) = policy
        .distribution
        .internal
        .iter()
        .find(|entry| !is_valid_pattern(entry))
    {
        return Err(PolicyProblem::InvalidLicensesToml {
            line: None,
            message: format!("[distribution] internal: invalid label pattern {bad:?}"),
        });
    }
    policy.tables.validate()?;
    for adjustment in &policy.families {
        policy.tables.validate_family(adjustment)?;
    }
    for entry in &policy.inventory {
        validate_license_inventory(entry)?;
    }
    Ok(policy)
}

#[cfg(test)]
#[path = "license_policy_tests.rs"]
mod license_policy_tests;
