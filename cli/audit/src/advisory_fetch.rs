use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

use super::advisory;
use super::vuln::{Advisory, AdvisoryKind};

pub const CURL_PROGRAM: &str = "curl";

pub const PARALLEL_MAX: u32 = 16;

const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(15);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FetchLimits {
    pub connect_timeout_seconds: u32,
    pub max_seconds: u32,
    pub retries: u32,
    pub retry_delay_seconds: u32,
}

pub const DEFAULT_LIMITS: FetchLimits = FetchLimits {
    connect_timeout_seconds: 30,
    max_seconds: 600,
    retries: 3,
    retry_delay_seconds: 5,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FetchPlan {
    pub program: String,
    pub argv: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum FetchError {
    #[error("{url:?} is not an https or file URL")]
    BadUrl { url: String },
    #[error("fetch limits {limits:?} leave no room for one transfer")]
    BadLimits { limits: FetchLimits },
    #[error("could not fetch {url}: {detail}")]
    Fetch { url: String, detail: String },
    #[error("the {family} archive is unreadable: {detail}")]
    Archive { family: String, detail: String },
    #[error("the {family} archive holds no JSON entry")]
    NoJsonEntries { family: String },
    #[error("the {family} data holds no advisory")]
    NoAdvisories { family: String },
    #[error("{family} entry {name:?} is not an advisory object or array: {detail}")]
    BadEntry {
        family: String,
        name: String,
        detail: String,
    },
    #[error("{family} entry {name:?} is not valid JSON: {detail}")]
    BadEntryJson {
        family: String,
        name: String,
        detail: String,
    },
}

#[cfg(test)]
pub fn fetch_plan(
    url: &str,
    destination: &std::path::Path,
    limits: FetchLimits,
) -> Result<FetchPlan, FetchError> {
    fetch_many_plan(&[(url.to_owned(), destination.to_path_buf())], limits, 1)
}

pub fn fetch_many_plan(
    downloads: &[(String, PathBuf)],
    limits: FetchLimits,
    parallel_max: u32,
) -> Result<FetchPlan, FetchError> {
    for (url, _) in downloads {
        if !advisory::is_accepted_url(url) {
            return Err(FetchError::BadUrl { url: url.clone() });
        }
    }
    if limits.connect_timeout_seconds == 0
        || limits.retry_delay_seconds == 0
        || limits.max_seconds <= limits.connect_timeout_seconds
    {
        return Err(FetchError::BadLimits { limits });
    }
    let mut argv = [
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https,file",
        "--proto-redir",
        "=https",
        "--connect-timeout",
    ]
    .map(str::to_owned)
    .to_vec();
    argv.push(limits.connect_timeout_seconds.to_string());
    argv.push("--max-time".to_owned());
    argv.push(limits.max_seconds.to_string());
    argv.push("--retry".to_owned());
    argv.push(limits.retries.to_string());
    argv.push("--retry-delay".to_owned());
    argv.push(limits.retry_delay_seconds.to_string());
    if downloads.len() > 1 {
        argv.push("--parallel".to_owned());
        argv.push("--parallel-max".to_owned());
        argv.push(parallel_max.to_string());
    }
    for (url, destination) in downloads {
        argv.push("--output".to_owned());
        argv.push(destination.display().to_string());
        argv.push(url.clone());
    }
    Ok(FetchPlan {
        program: CURL_PROGRAM.to_owned(),
        argv,
    })
}

pub fn fetch_many(downloads: &[(String, PathBuf)]) -> Result<(), FetchError> {
    let mut remote = Vec::new();
    for (url, destination) in downloads {
        match advisory::file_url_path(url) {
            Some(source) => {
                std::fs::copy(&source, destination).map_err(|error| FetchError::Fetch {
                    url: url.clone(),
                    detail: error.to_string(),
                })?;
            }
            None => remote.push((url.clone(), destination.clone())),
        }
    }
    let Some((first, _)) = remote.first() else {
        return Ok(());
    };
    let plan = fetch_many_plan(&remote, DEFAULT_LIMITS, PARALLEL_MAX)?;
    dx_process::capture::run_checked(
        Command::new(&plan.program).args(&plan.argv),
        FETCH_TIMEOUT,
    )
    .map_err(|error| FetchError::Fetch {
        url: if remote.len() == 1 {
            first.clone()
        } else {
            format!("{first} and {} more", remote.len() - 1)
        },
        detail: error.to_string(),
    })?;
    match remote.iter().find(|(_, file)| !file.is_file()) {
        Some((url, _)) => Err(FetchError::Fetch {
            url: url.clone(),
            detail: "curl wrote nothing".to_owned(),
        }),
        None => Ok(()),
    }
}

const ARCHIVE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 21,
    max_entry_bytes: 64 << 20,
    max_total_bytes: 4 << 30,
};

pub fn osv_records(family: &str, archive: &[u8]) -> Result<Vec<u8>, FetchError> {
    let mut entries = Vec::new();
    dx_archive::visit(
        std::io::Cursor::new(archive),
        dx_archive::Format::Zip,
        ARCHIVE_LIMITS,
        |name, kind, body| {
            let is_json = std::path::Path::new(name)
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

pub fn merge_entries(family: &str, entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, FetchError> {
    let mut ordered: Vec<&(String, Vec<u8>)> = entries.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));
    if ordered.is_empty() {
        return Err(FetchError::NoJsonEntries {
            family: family.to_owned(),
        });
    }
    let mut advisories: Vec<serde_json::Value> = Vec::new();
    for (name, bytes) in ordered {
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

pub fn records(family: &str, body: &[u8]) -> Result<Vec<u8>, FetchError> {
    if family != "cpan" {
        return osv_records(family, body);
    }
    let text = std::str::from_utf8(body).map_err(|error| FetchError::BadEntryJson {
        family: family.to_owned(),
        name: "cpan-security-advisory.json".to_owned(),
        detail: error.to_string(),
    })?;
    cpan_records(text)
}

#[derive(Deserialize)]
struct CpanRelease {
    dists: std::collections::BTreeMap<String, CpanDistribution>,
}

#[derive(Deserialize)]
struct CpanDistribution {
    #[serde(default)]
    advisories: Vec<CpanAdvisory>,
}

#[derive(Deserialize)]
struct CpanAdvisory {
    id: String,
    #[serde(default)]
    affected_versions: Vec<String>,
    #[serde(default)]
    fixed_versions: Vec<String>,
    severity: Option<String>,
}

pub fn cpan_records(text: &str) -> Result<Vec<u8>, FetchError> {
    let bad = |detail: String| FetchError::BadEntryJson {
        family: "cpan".to_owned(),
        name: "cpan-security-advisory.json".to_owned(),
        detail,
    };
    let release: CpanRelease = serde_json::from_str(text).map_err(|error| bad(error.to_string()))?;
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
                        .map(|v| v.trim_start_matches(['>', '=', ' ']).to_owned())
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
pub fn yanked_advisories(set: &str, yanked: &[(String, String)]) -> Vec<Advisory> {
    let mut sorted: Vec<&(String, String)> = yanked.iter().collect();
    sorted.sort();
    sorted.dedup();
    sorted
        .into_iter()
        .map(|(name, version)| Advisory {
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
