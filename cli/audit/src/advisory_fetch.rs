use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use serde::Deserialize;
use std::path::PathBuf;

use super::advisory;
use super::vuln::{Advisory, AdvisoryKind};
use core::str;
use std::collections;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::Mutex;
use std::thread;

pub(in crate) const PARALLEL_MAX: u32 = 16;

const BODY_LIMIT: u64 = 2 << 30;

pub(in crate) const DEFAULT_LIMITS: FetchLimits = FetchLimits {
    connect_timeout_seconds: 30,
    stall_timeout_seconds: 60,
    retries: 3,
    retry_delay_seconds: 5,
};

const ARCHIVE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 21,
    max_entry_bytes: 64 << 20,
    max_total_bytes: 4 << 30,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate) struct FetchLimits {
    pub connect_timeout_seconds: u32,
    pub retries: u32,
    pub retry_delay_seconds: u32,
    pub stall_timeout_seconds: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The fetch error enum.
#[non_exhaustive]
pub enum FetchError {
    #[error("the {family} archive is unreadable: {detail}")]
    /// The archive variant.
    Archive {
        /// The family.
        family: String,
        /// The detail.
        detail: String,
    },
    #[error("{family} entry {name:?} is not an advisory object or array: {detail}")]
    /// The bad entry variant.
    BadEntry {
        /// The family.
        family: String,
        /// The name.
        name: String,
        /// The detail.
        detail: String,
    },
    #[error("{family} entry {name:?} is not valid JSON: {detail}")]
    /// The bad entry json variant.
    BadEntryJson {
        /// The family.
        family: String,
        /// The name.
        name: String,
        /// The detail.
        detail: String,
    },
    #[error("fetch limits {limits:?} leave no room for one transfer")]
    /// The bad limits variant.
    BadLimits {
        /// The limits.
        limits: FetchLimits,
    },
    #[error("{url:?} is not an https or file URL")]
    /// The bad url variant.
    BadUrl {
        /// The url.
        url: String,
    },
    #[error("could not fetch {url}: {detail}")]
    /// The fetch variant.
    Fetch {
        /// The url.
        url: String,
        /// The detail.
        detail: String,
    },
    #[error("the {family} data holds no advisory")]
    /// The no advisories variant.
    NoAdvisories {
        /// The family.
        family: String,
    },
    #[error("the {family} archive holds no JSON entry")]
    /// The no json entries variant.
    NoJsonEntries {
        /// The family.
        family: String,
    },
}

#[derive(Deserialize)]
struct CpanRelease {
    dists: collections::BTreeMap<String, CpanDistribution>,
}

#[derive(Deserialize)]
struct CpanDistribution {
    #[serde(default)]
    advisories: Vec<CpanAdvisory>,
}

#[derive(Deserialize)]
struct CpanAdvisory {
    #[serde(default)]
    affected_versions: Vec<String>,
    #[serde(default)]
    fixed_versions: Vec<String>,
    id: String,
    severity: Option<String>,
}

pub(in crate) fn check_fetch(
    downloads: &[(String, PathBuf)],
    limits: FetchLimits,
) -> Result<(), FetchError> {
    for &(ref url, _) in downloads {
        if !advisory::is_accepted_url(url) {
            return Err(FetchError::BadUrl { url: url.clone() });
        }
    }
    if limits.connect_timeout_seconds == 0
        || limits.stall_timeout_seconds == 0
        || limits.retry_delay_seconds == 0
    {
        return Err(FetchError::BadLimits { limits });
    }
    Ok(())
}

fn client(limits: FetchLimits) -> Result<dx_http::Client, FetchError> {
    let delay = Duration::from_secs(u64::from(limits.retry_delay_seconds));
    dx_http::Client::new(dx_http::Settings {
        connect_timeout: Duration::from_secs(u64::from(limits.connect_timeout_seconds)),
        idle_timeout: Duration::from_secs(u64::from(limits.stall_timeout_seconds)),
        attempts: limits.retries.saturating_add(1),
        first_backoff: delay,
        max_backoff: delay,
        ..dx_http::Settings::default()
    })
    .map_err(|error| FetchError::Fetch {
        url: String::new(),
        detail: error.to_string(),
    })
}

/// Fetch many.
#[inline]
pub fn fetch_many(downloads: &[(String, PathBuf)]) -> Result<(), FetchError> {
    fetch_many_with(downloads, DEFAULT_LIMITS, PARALLEL_MAX)
}

pub(in crate) fn fetch_many_with(
    downloads: &[(String, PathBuf)],
    limits: FetchLimits,
    parallel_max: u32,
) -> Result<(), FetchError> {
    check_fetch(downloads, limits)?;
    let mut remote = Vec::new();
    for &(ref url, ref destination) in downloads {
        match advisory::file_url_path(url) {
            Some(source) => {
                fs::copy(&source, destination).map_err(|error| FetchError::Fetch {
                    url: url.clone(),
                    detail: error.to_string(),
                })?;
            }
            None => remote.push((url.as_str(), destination.as_path())),
        }
    }
    if remote.is_empty() {
        return Ok(());
    }
    let client = client(limits)?;
    let next = AtomicUsize::new(0);
    let workers = remote
        .len()
        .min(usize::try_from(parallel_max.max(1)).unwrap_or(usize::MAX));
    let failures = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..workers {
            let _worker = scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(ref url, ref destination)) = remote.get(index) else {
                        return;
                    };
                    if let Err(error) = client.download_to(url, &[], destination, BODY_LIMIT) {
                        let failure = FetchError::Fetch {
                            url: (*url).to_owned(),
                            detail: error.to_string(),
                        };
                        if let Ok(mut all) = failures.lock() {
                            all.push((index, failure));
                        }
                        return;
                    }
                }
            });
        }
    });
    let mut failures_checked = failures.into_inner().unwrap_or_default();
    failures_checked.sort_by_key(|(index, _)| *index);
    match failures_checked.into_iter().next() {
        Some((_, failure)) => Err(failure),
        None => Ok(()),
    }
}

pub(in crate) fn osv_records(family: &str, archive: &[u8]) -> Result<Vec<u8>, FetchError> {
    let mut entries = Vec::new();
    dx_archive::visit(
        Cursor::new(archive),
        dx_archive::Format::Zip,
        ARCHIVE_LIMITS,
        |name, kind, body| {
            let is_json = Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if kind == dx_archive::EntryKind::File && is_json {
                let mut bytes = Vec::new();
                body.read_to_end(&mut bytes)?;
                entries.push((name.to_owned(), bytes));
            }
            Ok(())
        },
    )
    .map_err(|error| FetchError::Archive {
        family: family.to_owned(),
        detail: error.to_string(),
    })?;
    merge_entries(family, &entries)
}

pub(in crate) fn merge_entries(
    family: &str,
    entries: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, FetchError> {
    let mut ordered: Vec<&(String, Vec<u8>)> = entries.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));
    if ordered.is_empty() {
        return Err(FetchError::NoJsonEntries {
            family: family.to_owned(),
        });
    }
    let mut advisories: Vec<serde_json::Value> = Vec::new();
    for &(ref name, ref bytes) in ordered {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|error| FetchError::BadEntryJson {
                family: family.to_owned(),
                name: name.clone(),
                detail: error.to_string(),
            })?;
        match value {
            serde_json::Value::Array(items) => advisories.extend(items),
            serde_json::Value::Object(_) => advisories.push(value),
            other @ (serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_)) => {
                return Err(FetchError::BadEntry {
                    family: family.to_owned(),
                    name: name.clone(),
                    detail: format!("{other}"),
                });
            }
        }
    }
    if advisories.is_empty() {
        return Err(FetchError::NoAdvisories {
            family: family.to_owned(),
        });
    }
    serde_json::to_vec(&advisories).map_err(|error| FetchError::BadEntry {
        family: family.to_owned(),
        name: "<merged>".to_owned(),
        detail: error.to_string(),
    })
}

/// Records.
#[inline]
pub fn records(family: &str, body: &[u8]) -> Result<Vec<u8>, FetchError> {
    if family != "cpan" {
        return osv_records(family, body);
    }
    let text = str::from_utf8(body).map_err(|error| FetchError::BadEntryJson {
        family: family.to_owned(),
        name: "cpan-security-advisory.json".to_owned(),
        detail: error.to_string(),
    })?;
    cpan_records(text)
}

/// Cpan records.
#[inline]
pub fn cpan_records(text: &str) -> Result<Vec<u8>, FetchError> {
    let bad = |detail: String| FetchError::BadEntryJson {
        family: "cpan".to_owned(),
        name: "cpan-security-advisory.json".to_owned(),
        detail,
    };
    let release: CpanRelease =
        serde_json::from_str(text).map_err(|error| bad(error.to_string()))?;
    let mut found = Vec::new();
    for (name, distribution) in release.dists {
        for item in distribution.advisories {
            for versions in item.affected_versions {
                found.push(Advisory {
                    id: item.id.clone(),
                    package: name.clone(),
                    versions: versions
                        .split(',')
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join(", "),
                    severity: item.severity.clone().unwrap_or_default(),
                    fixed: item
                        .fixed_versions
                        .iter()
                        .map(|value| value.trim_start_matches(['>', '=', ' ']).to_owned())
                        .collect(),
                    set: "cpan".to_owned(),
                    kind: AdvisoryKind::default(),
                });
            }
        }
    }
    if found.is_empty() {
        return Err(FetchError::NoAdvisories {
            family: "cpan".to_owned(),
        });
    }
    serde_json::to_vec(&found).map_err(|error| bad(error.to_string()))
}

#[must_use]
/// Yanked advisories.
#[inline]
pub fn yanked_advisories(set: &str, yanked: &[(String, String)]) -> Vec<Advisory> {
    let mut sorted: Vec<&(String, String)> = yanked.iter().collect();
    sorted.sort();
    sorted.dedup();
    sorted
        .into_iter()
        .map(|&(ref name, ref version)| Advisory {
            id: format!("YANKED-{version}"),
            package: name.clone(),
            versions: format!("={version}"),
            severity: "unknown".to_owned(),
            fixed: Vec::new(),
            set: set.to_owned(),
            kind: AdvisoryKind::Yanked,
        })
        .collect()
}

#[cfg(test)]
#[path = "advisory_fetch_tests.rs"]
mod advisory_fetch_tests;
