use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_audit::advisory;
use dx_audit::advisory_fetch;
use dx_audit::advisory_live::{AdvisoryLoadError, download, newest_on_disk, read_text};
use dx_audit::vuln::{Advisory, LockedPackage, PackageSource};
use dx_error::DxError;

use dx_update::discover::cargo;
use dx_update::discover::pypi;
use dx_update::discover::pypi::DEFAULT_BASE;

#[cfg(test)]
#[path = "advisory_live_tests.rs"]
mod tests;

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

pub(super) fn load_yanked(
    workspace: &Path,
    key: &str,
    label: &str,
    packages: &[LockedPackage],
    today: &str,
    offline: bool,
    base: Option<&str>,
) -> Result<Vec<Advisory>, AdvisoryLoadError> {
    let Some(family) = advisory::yanked_family(key) else {
        return Ok(Vec::new());
    };
    let pypi = key == advisory::PYPI_FAMILY;
    let wanted: BTreeMap<String, Vec<&LockedPackage>> = packages
        .iter()
        .filter(|package| package.source == PackageSource::Registry)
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
    let fetch_error = |detail: String| AdvisoryLoadError::Fetch {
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
            AdvisoryLoadError::Parse {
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
            return Err(AdvisoryLoadError::OfflineRequired {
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
