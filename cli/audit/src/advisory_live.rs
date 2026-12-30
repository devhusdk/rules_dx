use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::sync::Arc;
use std::env;
use std::fs;
use std::io::Error;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::advisory::{self, CACHE_REL};
use crate::advisory_fetch::{self, Reply};
use crate::vuln::{self, Advisory};
use dx_error::{DxError, Location};
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "advisory_live_tests.rs"]
mod tests;

#[derive(Clone, Debug, thiserror::Error)]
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
        error: Arc<Error>,
    },
    #[error("could not obtain current advisory data for {set}: unsupported set")]
    Unsupported { set: String },
    #[error("could not obtain current advisory data for {set}: {rel} is not valid UTF-8")]
    Utf8 { set: String, rel: String },
}

impl AdvisoryLoadError {
    fn for_set(mut self, label: &str) -> Self {
        match &mut self {
            Self::Fetch { set, .. }
            | Self::OfflineRequired { set, .. }
            | Self::Parse { set, .. }
            | Self::Unsupported { set }
            | Self::Utf8 { set, .. } => label.clone_into(set),
            Self::Read { .. } => {}
        }
        self
    }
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

type Loaded = Result<Rc<[Advisory]>, AdvisoryLoadError>;

#[derive(Debug)]
pub struct FamilyAdvisories<'input> {
    base: Option<String>,
    loaded: BTreeMap<String, Loaded>,
    offline: bool,
    workspace: &'input Path,
}

impl<'input> FamilyAdvisories<'input> {
    #[must_use]
    #[inline]
    pub const fn new(workspace: &'input Path, offline: bool, base: Option<String>) -> Self {
        Self {
            base,
            loaded: BTreeMap::new(),
            offline,
            workspace,
        }
    }

    #[inline]
    pub fn load(&mut self, key: &str, label: &str) -> Loaded {
        let family = advisory::advisory_family(key).unwrap_or(key);
        if let Some(loaded) = self.loaded.get(family) {
            return loaded.clone().map_err(|error| error.for_set(label));
        }
        let loaded = load_advisories(
            self.workspace,
            family,
            label,
            self.offline,
            self.base.as_deref(),
        )
        .map(Rc::from);
        let _first = self.loaded.insert(family.to_owned(), loaded.clone());
        loaded
    }
}

#[inline]
pub fn load_advisories(
    workspace: &Path,
    key: &str,
    label: &str,
    offline: bool,
    base: Option<&str>,
) -> Result<Vec<Advisory>, AdvisoryLoadError> {
    let family = advisory::advisory_family(key).unwrap_or(key);
    let source =
        advisory::advisory_source(family).ok_or_else(|| AdvisoryLoadError::Unsupported {
            set: label.to_owned(),
        })?;
    let path = if offline {
        on_disk(workspace, family, label)?
    } else {
        let path = advisory::cache_path(workspace, &format!("{family}.json"));
        let url = advisory::source_url(&source, base);
        refresh(&path, family, &|etag| {
            advisory_fetch::ask(&url, etag).map_err(|error| error.to_string())
        })
        .map_err(|detail| AdvisoryLoadError::Fetch {
            set: label.to_owned(),
            family: family.to_owned(),
            detail,
        })?;
        path
    };
    let text = read_text(&path, label)?;
    vuln::parse_snapshot(&text).map_err(|detail| AdvisoryLoadError::Parse {
        set: label.to_owned(),
        detail: detail.to_string(),
    })
}

#[inline]
pub fn on_disk(workspace: &Path, family: &str, label: &str) -> Result<PathBuf, AdvisoryLoadError> {
    let path = advisory::cache_path(workspace, &format!("{family}.json"));
    if path.is_file() {
        Ok(path)
    } else {
        Err(AdvisoryLoadError::OfflineRequired {
            set: label.to_owned(),
            detail: format!("no {family} advisories under {CACHE_REL}"),
        })
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Stamp {
    converter: String,
    etag: String,
    records: String,
}

fn converter() -> Result<&'static str, String> {
    static DIGEST: OnceLock<String> = OnceLock::new();
    if let Some(digest) = DIGEST.get() {
        return Ok(digest);
    }
    let digest = env::current_exe()
        .and_then(|exe| dx_digest::sha256_file_hex(&exe))
        .map_err(|error| format!("could not hash the running dx: {error}"))?;
    Ok(DIGEST.get_or_init(|| digest))
}

fn known_etag(path: &Path, stamp: &Path) -> Option<String> {
    let stamp: Stamp = serde_json::from_slice(&fs::read(stamp).ok()?).ok()?;
    let unchanged = stamp.converter == converter().ok()?
        && stamp.records == dx_digest::sha256_file_hex(path).ok()?;
    unchanged.then_some(stamp.etag)
}

pub(crate) fn refresh(
    path: &Path,
    family: &str,
    ask: &dyn Fn(Option<&str>) -> Result<Reply, String>,
) -> Result<(), String> {
    let stamp = path.with_extension("stamp");
    let Reply::Changed { body, etag } = ask(known_etag(path, &stamp).as_deref())? else {
        return Ok(());
    };
    let records = advisory_fetch::records(family, &body).map_err(|error| error.to_string())?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    dx_atomic_fs::discard_file(&stamp);
    dx_atomic_fs::write_dx_file(path, &records).map_err(|error| error.to_string())?;
    if let Some(etag) = etag {
        let written = Stamp {
            converter: converter()?.to_owned(),
            etag,
            records: dx_digest::sha256_hex(&records),
        };
        let json = serde_json::to_vec(&written).map_err(|error| error.to_string())?;
        dx_atomic_fs::write_dx_file(&stamp, &json).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[inline]
pub fn read_text(path: &Path, label: &str) -> Result<String, AdvisoryLoadError> {
    let bytes = fs::read(path).map_err(|error| AdvisoryLoadError::Read {
        rel: path.display().to_string(),
        error: Arc::new(error),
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
