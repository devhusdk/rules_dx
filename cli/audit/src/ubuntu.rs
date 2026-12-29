use crate::advisory_fetch::{FetchError, visit_json};
use crate::locks::sort_unique;
use crate::vuln::{Advisory, AdvisoryKind, LockedPackage, PackageSource};
use alloc::collections::BTreeMap;
use dx_error::DxError;
use serde::Deserialize;

#[cfg(test)]
#[path = "ubuntu_tests.rs"]
mod tests;

const SET: &str = "apt";

pub(crate) const FAMILY: &str = "ubuntu";

const RELEASES: &[(&str, &str)] = &[("focal", "20.04"), ("jammy", "22.04"), ("noble", "24.04")];

const PRIORITIES: [&str; 5] = ["negligible", "low", "medium", "high", "critical"];

#[derive(Deserialize)]
struct Lock {
    input_data: LockInput,
    packages: Vec<LockEntry>,
}

#[derive(Deserialize)]
struct LockInput {
    sources: Vec<LockSource>,
}

#[derive(Deserialize)]
struct LockSource {
    suites: Vec<String>,
}

#[derive(Deserialize)]
struct LockEntry {
    name: String,
    version: String,
}

#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    affected: Vec<Affected>,
    id: String,
    #[serde(default)]
    related: Vec<String>,
    withdrawn: Option<String>,
}

#[derive(Deserialize)]
struct Affected {
    #[serde(default)]
    ecosystem_specific: Specific,
    package: AffectedPackage,
}

#[derive(Deserialize)]
struct AffectedPackage {
    ecosystem: String,
}

#[derive(Default, Deserialize)]
struct Specific {
    #[serde(default)]
    binaries: Vec<Binaries>,
    ubuntu_priority: Option<String>,
}

#[derive(Deserialize)]
#[serde(try_from = "BTreeMap<String, String>")]
struct Binaries(Vec<(String, String)>);

impl TryFrom<BTreeMap<String, String>> for Binaries {
    type Error = &'static str;

    fn try_from(mut fields: BTreeMap<String, String>) -> Result<Self, Self::Error> {
        match (
            fields.remove("binary_name"),
            fields.remove("binary_version"),
        ) {
            (Some(name), Some(version)) => Ok(Self(vec![(name, version)])),
            (None, None) => Ok(Self(fields.into_iter().collect())),
            (Some(_), None) => Err("a binary without `binary_version`"),
            (None, Some(_)) => Err("a binary without `binary_name`"),
        }
    }
}

fn parse_lock(text: &str) -> Result<Lock, DxError> {
    serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid {SET} lock: {error}")))
}

#[inline]
pub fn parse_apt_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<LockedPackage> = parse_lock(text)?
        .packages
        .into_iter()
        .map(|package| LockedPackage {
            source: PackageSource::Registry,
            ..LockedPackage::new(SET, package.name.as_str(), package.version.as_str())
        })
        .collect();
    sort_unique(&mut out);
    Ok(out)
}

#[inline]
pub fn advisory_family<'a>(locks: impl IntoIterator<Item = &'a str>) -> Result<String, DxError> {
    let mut found: Option<&str> = None;
    for text in locks {
        for suite in parse_lock(text)?
            .input_data
            .sources
            .iter()
            .flat_map(|source| &source.suites)
        {
            let release = release_of(suite).ok_or_else(|| {
                DxError::failure(format!(
                    "Ubuntu suite {suite:?} is not of a release with security notices dx reads: {}",
                    RELEASES
                        .iter()
                        .map(|&(name, _)| name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?;
            if let Some(other) = found.filter(|other| *other != release) {
                return Err(DxError::failure(format!(
                    "the lock mixes Ubuntu {other} and {release}; lock each release on its own"
                )));
            }
            found = Some(release);
        }
    }
    found
        .map(|release| format!("{FAMILY}-{release}"))
        .ok_or_else(|| DxError::failure("the lock names no Ubuntu suite"))
}

fn release_of(suite: &str) -> Option<&'static str> {
    let codename = suite.split_once('-').map_or(suite, |(name, _)| name);
    RELEASES
        .iter()
        .find(|&&(name, _)| name == codename)
        .map(|&(_, release)| release)
}

pub(crate) fn family_release(family: &str) -> Option<&str> {
    family.strip_prefix(FAMILY)?.strip_prefix('-')
}

#[derive(Default)]
struct Notices {
    notices: Vec<Record>,
    priorities: BTreeMap<String, usize>,
}

impl Notices {
    fn add(&mut self, bytes: &[u8]) -> serde_json::Result<()> {
        let record: Record = serde_json::from_slice(bytes)?;
        if record.withdrawn.is_some() {
            return Ok(());
        }
        if record.id.starts_with("USN-") {
            self.notices.push(record);
        } else if let Some(rank) = record
            .affected
            .iter()
            .filter_map(|affected| affected.ecosystem_specific.ubuntu_priority.as_deref())
            .filter_map(|name| PRIORITIES.iter().position(|priority| *priority == name))
            .max()
        {
            let _previous = self.priorities.insert(record.id, rank);
        }
        Ok(())
    }

    fn advisories(self, release: &str) -> Vec<Advisory> {
        let ecosystem = format!("Ubuntu:{release}:LTS");
        let mut out = Vec::new();
        for notice in self.notices {
            let severity = notice
                .related
                .iter()
                .filter_map(|id| self.priorities.get(id))
                .max()
                .and_then(|&rank| PRIORITIES.get(rank))
                .map_or("", |&priority| match priority {
                    "negligible" => "low",
                    other => other,
                });
            for (package, fixed) in notice
                .affected
                .into_iter()
                .filter(|affected| affected.package.ecosystem == ecosystem)
                .flat_map(|affected| affected.ecosystem_specific.binaries)
                .flat_map(|binaries| binaries.0)
            {
                out.push(Advisory {
                    aliases: Vec::new(),
                    fixed: vec![fixed.clone()],
                    id: notice.id.clone(),
                    kind: AdvisoryKind::default(),
                    package,
                    set: SET.to_owned(),
                    severity: severity.to_owned(),
                    versions: format!("<{fixed}"),
                });
            }
        }
        out.sort_by(|left, right| {
            (&left.id, &left.package, &left.versions).cmp(&(
                &right.id,
                &right.package,
                &right.versions,
            ))
        });
        out.dedup();
        out
    }
}

pub(crate) fn records(family: &str, release: &str, archive: &[u8]) -> Result<Vec<u8>, FetchError> {
    let mut notices = Notices::default();
    visit_json(family, archive, |name, bytes| {
        notices
            .add(&bytes)
            .map_err(|error| FetchError::BadEntryJson {
                detail: error.to_string(),
                family: family.to_owned(),
                name: name.to_owned(),
            })
    })?;
    let found = notices.advisories(release);
    if found.is_empty() {
        return Err(FetchError::NoAdvisories {
            family: family.to_owned(),
        });
    }
    serde_json::to_vec(&found).map_err(|error| FetchError::BadEntry {
        detail: error.to_string(),
        family: family.to_owned(),
        name: "<merged>".to_owned(),
    })
}
