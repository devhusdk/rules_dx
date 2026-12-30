use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use serde::Deserialize;
use std::path::PathBuf;

use super::advisory;
use super::ubuntu;
use super::vuln::{self, Advisory, AdvisoryKind};
use alloc::collections;
use core::str;
use std::fs;
use std::io::{self, Cursor};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::thread;

pub(crate) const PARALLEL_MAX: u32 = 16;

const BODY_LIMIT: u64 = 2 << 30i32;

pub(crate) const DEFAULT_LIMITS: FetchLimits = FetchLimits {
    connect_timeout_seconds: 30,
    retries: 3,
    retry_delay_seconds: 5,
    stall_timeout_seconds: 60,
};

const ARCHIVE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 21i32,
    max_entry_bytes: 64 << 20i32,
    max_total_bytes: 4 << 30i32,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FetchLimits {
    pub connect_timeout_seconds: u32,
    pub retries: u32,
    pub retry_delay_seconds: u32,
    pub stall_timeout_seconds: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum FetchError {
    #[error("the {family} archive is unreadable: {detail}")]
    Archive { detail: String, family: String },
    #[error("{family} entry {name:?} is not an advisory object or array: {detail}")]
    BadEntry {
        detail: String,
        family: String,
        name: String,
    },
    #[error("{family} entry {name:?} is not valid JSON: {detail}")]
    BadEntryJson {
        detail: String,
        family: String,
        name: String,
    },
    #[error("fetch limits {limits:?} leave no room for one transfer")]
    BadLimits { limits: FetchLimits },
    #[error("{url:?} is not an https or file URL")]
    BadUrl { url: String },
    #[error("could not fetch {url}: {detail}")]
    Fetch { detail: String, url: String },
    #[error("the {family} data holds no advisory")]
    NoAdvisories { family: String },
    #[error("the {family} archive holds no JSON entry")]
    NoJsonEntries { family: String },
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

pub(crate) fn check_fetch(
    downloads: &[(String, PathBuf)],
    limits: FetchLimits,
) -> Result<(), FetchError> {
    for entry in downloads {
        if !advisory::is_accepted_url(&entry.0) {
            return Err(FetchError::BadUrl {
                url: entry.0.clone(),
            });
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
        detail: error.to_string(),
        url: String::new(),
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Reply {
    Changed { body: Vec<u8>, etag: Option<String> },
    Unchanged,
}

pub(crate) fn ask(url: &str, etag: Option<&str>) -> Result<Reply, FetchError> {
    let failed = |detail: String| FetchError::Fetch {
        detail,
        url: url.to_owned(),
    };
    if !advisory::is_accepted_url(url) {
        return Err(FetchError::BadUrl {
            url: url.to_owned(),
        });
    }
    if let Some(source) = advisory::file_url_path(url) {
        let body = fs::read(&source).map_err(|error| failed(error.to_string()))?;
        return Ok(Reply::Changed { body, etag: None });
    }
    let condition: Vec<(&str, &str)> = etag.iter().map(|&value| ("If-None-Match", value)).collect();
    let response = client(DEFAULT_LIMITS)?
        .send(
            dx_http::Method::Get,
            url,
            &condition,
            dx_http::Body::Empty,
            BODY_LIMIT,
        )
        .map_err(|error| failed(error.to_string()))?;
    let served = response
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    reply(response.status, etag.is_some(), served, response.body).map_err(failed)
}

static CLIENT: OnceLock<Result<dx_http::Client, FetchError>> = OnceLock::new();

#[inline]
pub fn query(url: &str, body: Option<&[u8]>) -> Result<Vec<u8>, String> {
    if !advisory::is_accepted_url(url) {
        return Err(FetchError::BadUrl {
            url: url.to_owned(),
        }
        .to_string());
    }
    if let Some(source) = advisory::file_url_path(url) {
        return fs::read(&source).map_err(|error| format!("{url}: {error}"));
    }
    let client = CLIENT
        .get_or_init(|| client(DEFAULT_LIMITS))
        .as_ref()
        .map_err(ToString::to_string)?;
    let (method, content) = match body {
        Some(bytes) => (dx_http::Method::Post, dx_http::Body::Bytes(bytes)),
        None => (dx_http::Method::Get, dx_http::Body::Empty),
    };
    let response = client
        .send(method, url, &[], content, BODY_LIMIT)
        .map_err(|error| format!("{url}: {error}"))?;
    if (200..=299).contains(&response.status) {
        Ok(response.body)
    } else {
        Err(format!("{url} answered status {}", response.status))
    }
}

pub(crate) fn reply(
    status: u16,
    conditional: bool,
    etag: Option<String>,
    body: Vec<u8>,
) -> Result<Reply, String> {
    match status {
        304 if conditional => Ok(Reply::Unchanged),
        200..=299 => Ok(Reply::Changed { body, etag }),
        other => Err(format!("the source answered status {other}")),
    }
}

#[inline]
pub fn fetch_many(downloads: &[(String, PathBuf)]) -> Result<(), FetchError> {
    fetch_many_with(downloads, DEFAULT_LIMITS, PARALLEL_MAX)
}

pub(crate) fn fetch_many_with(
    downloads: &[(String, PathBuf)],
    limits: FetchLimits,
    parallel_max: u32,
) -> Result<(), FetchError> {
    check_fetch(downloads, limits)?;
    let mut remote = Vec::new();
    for entry in downloads {
        let (url, destination) = (&entry.0, &entry.1);
        match advisory::file_url_path(url) {
            Some(source) => {
                let _unused =
                    fs::copy(&source, destination).map_err(|error| FetchError::Fetch {
                        detail: error.to_string(),
                        url: url.clone(),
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
                    let Some(&(url, destination)) = remote.get(index) else {
                        return;
                    };
                    if let Err(error) = client.download_to(url, &[], destination, BODY_LIMIT) {
                        let failure = FetchError::Fetch {
                            detail: error.to_string(),
                            url: url.to_owned(),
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
    failures_checked.sort_by_key(|&(index, _)| index);
    match failures_checked.into_iter().next() {
        Some((_, failure)) => Err(failure),
        None => Ok(()),
    }
}

pub(crate) fn visit_json(
    family: &str,
    archive: &[u8],
    mut add: impl FnMut(&str, Vec<u8>) -> Result<(), FetchError>,
) -> Result<(), FetchError> {
    let mut failure = None;
    let visited = dx_archive::visit(
        Cursor::new(archive),
        dx_archive::Format::Zip,
        ARCHIVE_LIMITS,
        |name, kind, body| {
            let is_json = Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if kind == dx_archive::EntryKind::File && is_json {
                let mut bytes = Vec::new();
                let _unused = body.read_to_end(&mut bytes)?;
                add(name, bytes).map_err(|error| {
                    let stop = io::Error::other(error.to_string());
                    failure = Some(error);
                    stop
                })?;
            }
            Ok(())
        },
    );
    if let Some(error) = failure {
        return Err(error);
    }
    visited.map_err(|error| FetchError::Archive {
        detail: error.to_string(),
        family: family.to_owned(),
    })
}

pub(crate) fn osv_records(family: &str, archive: &[u8]) -> Result<Vec<u8>, FetchError> {
    let mut entries = Vec::new();
    let mut listed = false;
    let mut records = 0usize;
    visit_json(family, archive, |name, bytes| {
        listed = true;
        let mut advisories = Vec::new();
        for record in osv_entry(family, name, &bytes)? {
            records += 1;
            let projected =
                vuln::project_osv_entry(record).map_err(|error| FetchError::BadEntry {
                    detail: error.to_string(),
                    family: family.to_owned(),
                    name: name.to_owned(),
                })?;
            advisories.extend(projected);
        }
        entries.push((name.to_owned(), advisories));
        Ok(())
    })?;
    if !listed {
        return Err(FetchError::NoJsonEntries {
            family: family.to_owned(),
        });
    }
    if records == 0 {
        return Err(FetchError::NoAdvisories {
            family: family.to_owned(),
        });
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let advisories: Vec<Advisory> = entries.into_iter().flat_map(|entry| entry.1).collect();
    serde_json::to_vec(&advisories).map_err(|error| FetchError::BadEntry {
        detail: error.to_string(),
        family: family.to_owned(),
        name: "<merged>".to_owned(),
    })
}

fn osv_entry(family: &str, name: &str, bytes: &[u8]) -> Result<Vec<serde_json::Value>, FetchError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| FetchError::BadEntryJson {
            detail: error.to_string(),
            family: family.to_owned(),
            name: name.to_owned(),
        })?;
    match value {
        serde_json::Value::Array(items) => Ok(items),
        serde_json::Value::Object(_) => Ok(vec![value]),
        other @ (serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_)) => Err(FetchError::BadEntry {
            detail: format!("{other}"),
            family: family.to_owned(),
            name: name.to_owned(),
        }),
    }
}

#[inline]
pub fn records(family: &str, body: &[u8]) -> Result<Vec<u8>, FetchError> {
    if let Some(release) = ubuntu::family_release(family) {
        return ubuntu::records(family, release, body);
    }
    if family != "cpan" {
        return osv_records(family, body);
    }
    let text = str::from_utf8(body).map_err(|error| FetchError::BadEntryJson {
        detail: error.to_string(),
        family: family.to_owned(),
        name: "cpan-security-advisory.json".to_owned(),
    })?;
    cpan_records(text)
}

#[inline]
pub fn cpan_records(text: &str) -> Result<Vec<u8>, FetchError> {
    let bad = |detail: String| FetchError::BadEntryJson {
        detail,
        family: "cpan".to_owned(),
        name: "cpan-security-advisory.json".to_owned(),
    };
    let release: CpanRelease =
        serde_json::from_str(text).map_err(|error| bad(error.to_string()))?;
    let mut found = Vec::new();
    for (name, distribution) in release.dists {
        for item in distribution.advisories {
            for versions in item.affected_versions {
                found.push(Advisory {
                    aliases: Vec::new(),
                    fixed: item
                        .fixed_versions
                        .iter()
                        .map(|value| value.trim_start_matches(['>', '=', ' ']).to_owned())
                        .collect(),
                    id: item.id.clone(),
                    kind: AdvisoryKind::default(),
                    package: name.clone(),
                    set: "cpan".to_owned(),
                    severity: item.severity.clone().unwrap_or_default(),
                    versions: versions
                        .split(',')
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join(", "),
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
#[inline]
pub fn yanked_advisories(set: &str, yanked: &[(String, String)]) -> Vec<Advisory> {
    let mut sorted: Vec<&(String, String)> = yanked.iter().collect();
    sorted.sort();
    sorted.dedup();
    sorted
        .into_iter()
        .map(|entry| {
            let (name, version) = (&entry.0, &entry.1);
            Advisory {
                aliases: Vec::new(),
                fixed: Vec::new(),
                id: format!("YANKED-{version}"),
                kind: AdvisoryKind::Yanked,
                package: name.clone(),
                set: set.to_owned(),
                severity: "unknown".to_owned(),
                versions: format!("={version}"),
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "advisory_fetch_tests.rs"]
mod advisory_fetch_tests;
