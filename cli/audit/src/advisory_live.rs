use std::fs;
use std::io::Error;
use std::path::{Path, PathBuf};

use crate::advisory::{self, CACHE_REL};
use crate::advisory_fetch;
use crate::vuln::{self, Advisory};
use dx_error::{DxError, Location};

#[cfg(test)]
#[path = "advisory_live_tests.rs"]
mod tests;

#[derive(Debug, thiserror::Error)]
pub enum AdvisoryLoadError {
    #[error("could not fetch the {family} advisories for {set}: {detail}")]
    Fetch {
        set: String,
        family: String,
        detail: String,
    },
    #[error(
        "no advisory data on disk for {set}: {detail} (run once without --offline to download it)"
    )]
    OfflineRequired { set: String, detail: String },
    #[error("could not obtain current advisory data for {set}: {detail}")]
    Parse { set: String, detail: String },
    #[error("could not read {rel}: {error}")]
    Read {
        rel: String,
        #[source]
        error: Error,
    },
    #[error("could not obtain current advisory data for {set}: unsupported set")]
    Unsupported { set: String },
    #[error("could not obtain current advisory data for {set}: {rel} is not valid UTF-8")]
    Utf8 { set: String, rel: String },
}

impl From<&AdvisoryLoadError> for DxError {
    #[inline]
    fn from(load_error: &AdvisoryLoadError) -> Self {
        let message = load_error.to_string();
        match *load_error {
            AdvisoryLoadError::Read { ref rel, ref error } => {
                Self::from_io(message, error).with_location(Some(Location::new(rel.as_str())))
            }
            AdvisoryLoadError::Utf8 { ref rel, .. } => {
                Self::failure(message).with_location(Some(Location::new(rel.as_str())))
            }
            AdvisoryLoadError::Fetch { .. } | AdvisoryLoadError::OfflineRequired { .. } => {
                Self::infra(message)
            }
            AdvisoryLoadError::Parse { .. } | AdvisoryLoadError::Unsupported { .. } => {
                Self::failure(message)
            }
        }
    }
}

#[inline]
pub fn load_advisories(
    workspace: &Path,
    key: &str,
    label: &str,
    today: &str,
    offline: bool,
    base: Option<&str>,
) -> Result<Vec<Advisory>, AdvisoryLoadError> {
    let (family, source) = advisory::advisory_family(key)
        .and_then(|family| Some((family, advisory::advisory_source(family)?)))
        .ok_or_else(|| AdvisoryLoadError::Unsupported {
            set: label.to_owned(),
        })?;
    let file_name = format!("{family}.json");
    let fetch_error = |detail: String| AdvisoryLoadError::Fetch {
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
    vuln::parse_snapshot(&text).map_err(|detail| AdvisoryLoadError::Parse {
        set: label.to_owned(),
        detail: detail.to_string(),
    })
}

#[inline]
pub fn newest_on_disk(
    workspace: &Path,
    family: &str,
    label: &str,
) -> Result<PathBuf, AdvisoryLoadError> {
    let name = format!("{family}.json");
    advisory::newest_day_with(workspace, &name)
        .map(|day| day.join(&name))
        .ok_or_else(|| AdvisoryLoadError::OfflineRequired {
            set: label.to_owned(),
            detail: format!("no {family} advisories under {CACHE_REL}"),
        })
}

#[inline]
pub fn read_text(path: &Path, label: &str) -> Result<String, AdvisoryLoadError> {
    let bytes = fs::read(path).map_err(|error| AdvisoryLoadError::Read {
        rel: path.display().to_string(),
        error,
    })?;
    String::from_utf8(bytes).map_err(|error| {
        tracing::info!(%error, "advisory data is not valid UTF-8");
        AdvisoryLoadError::Utf8 {
            set: label.to_owned(),
            rel: path.display().to_string(),
        }
    })
}

#[inline]
pub fn download(destination: &Path, urls: &[String]) -> Result<Vec<Vec<u8>>, String> {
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
