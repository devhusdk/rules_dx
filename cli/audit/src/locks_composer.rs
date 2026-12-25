use crate::locks::sort_unique;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::composer;

pub(crate) const COMPOSER_SET: &str = "packagist";

#[inline]
pub fn parse_composer_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut packages: Vec<_> = composer::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .into_iter()
        .map(|package| {
            let source = match package.directory {
                Some(path) => PackageSource::Directory(path),
                None if package.branch => {
                    PackageSource::Git(package.repository.unwrap_or_default())
                }
                None => PackageSource::Registry,
            };
            LockedPackage {
                revision: package.revision,
                source,
                ..LockedPackage::new(COMPOSER_SET, package.name, package.version)
            }
        })
        .collect();
    sort_unique(&mut packages);
    Ok(packages)
}
