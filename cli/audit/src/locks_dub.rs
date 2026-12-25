use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::dub::{self, Selection};

pub(crate) const DUB_SET: &str = "dub";

#[inline]
pub fn parse_dub_selections(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let selections = dub::selections(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    Ok(selections
        .into_iter()
        .map(|(name, selection)| {
            let (source, version) = match selection {
                Selection::Path(path) => (PackageSource::Directory(path), String::new()),
                Selection::Repository { url, version } => {
                    let url = url.strip_prefix("git+").unwrap_or(&url).to_owned();
                    (PackageSource::Git(url), version)
                }
                Selection::Version(version) if version.starts_with('~') => {
                    (PackageSource::Git(String::new()), version)
                }
                Selection::Version(version) => (PackageSource::Registry, version),
            };
            LockedPackage {
                source,
                ..LockedPackage::new(DUB_SET, name, version)
            }
        })
        .collect())
}
