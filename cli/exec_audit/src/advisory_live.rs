use alloc::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use dx_audit::advisory::{self, CACHE_REL};
use dx_audit::advisory_fetch;
use dx_audit::vuln::{Advisory, LockedPackage};
use dx_error::DxError;

use super::AuditError;
use dx_audit::vuln;
use dx_update::discover::cargo;
use dx_update::discover::pypi;
use dx_update::discover::pypi::DEFAULT_BASE;
use std::fs;

#[cfg(test)]
#[path = "advisory_live_tests.rs"]
mod tests;

/// Load advisories.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_advisories(
    workspace: &Path,
    key: &str,
    label: &str,
    today: &str,
    offline: bool,
    base: Option<&str>,
) -> Result<Vec<Advisory>, AuditError> {
    let (family, source) = advisory::advisory_family(key)
        .and_then(|family| Some((family, advisory::advisory_source(family)?)))
        .ok_or_else(|| AuditError::AdvisoryUnsupported {
            set: label.to_owned(),
        })?;
    let file_name = format!("{family}.json");
    let fetch_error = |detail: String| AuditError::AdvisoryFetch {
        set: label.to_owned(),
        family: family.to_owned(),
        detail,
    };
    let path = if offline {
        newest_on_disk(workspace, family, label)?
    } else {
        let path = advisory::day_dir(workspace, today).join(&file_name);
        if !path.is_file() {
            let url = advisory::source_url(source, base);
            let records = download(&path, &[url])
                .and_then(|mut bodies| {
                    let body = bodies.pop().unwrap_or_default();
                    advisory_fetch::records(family, &body).map_err(|error| error.to_string())
                })
                .map_err(fetch_error)?;
            dx_atomic_fs::write_atomic(&path, &records)
                .map_err(|error| fetch_error(error.to_string()))?;
            advisory::prune_other_days(workspace, today, &file_name);
        }
        path
    };
    let text = read_text(&path, label)?;
    vuln::parse_snapshot(&text).map_err(|detail| AuditError::AdvisoryParse {
        set: label.to_owned(),
        detail: detail.to_string(),
    })
}

fn yanked_urls(missing: &[&String], pypi: bool, base: Option<&str>) -> Result<Vec<String>, String> {
    missing
        .iter()
        .map(|name| {
            let url = if pypi {
                format!("{DEFAULT_BASE}/{name}/json")
            } else {
                let rel = cargo::index_path(name).map_err(|error| error.message().to_owned())?;
                format!("{}/{rel}", cargo::DEFAULT_BASE)
            };
            Ok(advisory::source_url(&url, base))
        })
        .collect()
}

/// Loads yanked releases for the locked packages.
pub(super) fn load_yanked(
    workspace: &Path,
    key: &str,
    label: &str,
    packages: &[LockedPackage],
    today: &str,
    offline: bool,
    base: Option<&str>,
) -> Result<Vec<Advisory>, AuditError> {
    let Some(family) = advisory::yanked_family(key) else {
        return Ok(Vec::new());
    };
    let pypi = key == advisory::PYPI_FAMILY;
    let wanted: BTreeMap<String, Vec<&LockedPackage>> = packages
        .iter()
        .filter(|package| !package.is_git && !package.is_private)
        .fold(BTreeMap::new(), |mut wanted, package| {
            let name = if pypi {
                dx_ecosystems::pep503_name(&package.name)
            } else {
                package.name.clone()
            };
            wanted.entry(name).or_default().push(package);
            wanted
        });
    let file_name = format!("{family}.json");
    let fetch_error = |detail: String| AuditError::AdvisoryFetch {
        set: label.to_owned(),
        family: family.to_owned(),
        detail,
    };
    let today_path = advisory::day_dir(workspace, today).join(&file_name);
    let path = if offline {
        newest_on_disk(workspace, family, label)?
    } else {
        today_path.clone()
    };
    let mut listed: BTreeMap<String, BTreeSet<String>> = if path.is_file() {
        serde_json::from_str(&read_text(&path, label)?).map_err(|error| {
            AuditError::AdvisoryParse {
                set: label.to_owned(),
                detail: format!("{}: {error}", path.display()),
            }
        })?
    } else {
        BTreeMap::new()
    };
    let missing: Vec<&String> = wanted
        .keys()
        .filter(|wanted_name| !listed.contains_key(*wanted_name))
        .collect();
    if !missing.is_empty() {
        if offline {
            return Err(AuditError::OfflineRequired {
                set: label.to_owned(),
                detail: format!(
                    "{} has no yanked-version data for {}",
                    path.display(),
                    missing
                        .iter()
                        .map(|missing_name| missing_name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
        }
        let urls = yanked_urls(&missing, pypi, base).map_err(fetch_error)?;
        let bodies = download(&today_path, &urls).map_err(fetch_error)?;
        for ((package, url), body) in missing.iter().zip(&urls).zip(&bodies) {
            let text = String::from_utf8_lossy(body);
            let versions = if pypi {
                pypi::yanked_releases(&text)
            } else {
                cargo::yanked_versions(&text)
            }
            .map_err(|error: DxError| fetch_error(format!("{url}: {}", error.message())))?;
            listed.extend([((*package).clone(), versions.into_iter().collect())]);
        }
        let json = serde_json::to_vec(&listed).map_err(|error| fetch_error(error.to_string()))?;
        dx_atomic_fs::write_atomic(&today_path, &json)
            .map_err(|error| fetch_error(error.to_string()))?;
        advisory::prune_other_days(workspace, today, &file_name);
    }
    let mut hits: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for (package_name, locked) in &wanted {
        let Some(versions) = listed.get(package_name) else {
            continue;
        };
        for package in locked {
            if versions.contains(&package.version) {
                hits.entry(package.set.as_str())
                    .or_default()
                    .push((package_name.clone(), package.version.clone()));
            }
        }
    }
    Ok(hits
        .into_iter()
        .flat_map(|(set, yanked)| advisory_fetch::yanked_advisories(set, &yanked))
        .collect())
}

fn newest_on_disk(workspace: &Path, family: &str, label: &str) -> Result<PathBuf, AuditError> {
    let name = format!("{family}.json");
    advisory::newest_day_with(workspace, &name)
        .map(|day| day.join(&name))
        .ok_or_else(|| AuditError::OfflineRequired {
            set: label.to_owned(),
            detail: format!("no {family} advisories under {CACHE_REL}"),
        })
}

fn read_text(path: &Path, label: &str) -> Result<String, AuditError> {
    let bytes = fs::read(path).map_err(|error| AuditError::Read {
        rel: path.display().to_string(),
        error,
    })?;
    String::from_utf8(bytes).map_err(|error| {
        tracing::info!(%error, "advisory data is not valid UTF-8");
        AuditError::AdvisoryUtf8 {
            set: label.to_owned(),
            rel: path.display().to_string(),
        }
    })
}

fn download(destination: &Path, urls: &[String]) -> Result<Vec<Vec<u8>>, String> {
    let parent = destination
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", destination.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let scratch = tempfile::Builder::new()
        .prefix(".fetch-")
        .tempdir_in(parent)
        .map_err(|error| format!("{}: {error}", parent.display()))?;
    let downloads: Vec<(String, PathBuf)> = urls
        .iter()
        .enumerate()
        .map(|(index, url)| (url.clone(), scratch.path().join(index.to_string())))
        .collect();
    advisory_fetch::fetch_many(&downloads).map_err(|error| error.to_string())?;
    downloads
        .iter()
        .map(|entry| fs::read(&entry.1).map_err(|error| format!("{}: {error}", entry.0)))
        .collect()
}
