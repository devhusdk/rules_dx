use crate::locks::sort_unique;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::composer;

pub(crate) const COMPOSER_SET: &str = "packagist";

#[inline]
pub fn parse_composer_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut packages: Vec<_> = composer::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .iter()
        .filter(|package| !package.branch)
        .map(|package| LockedPackage::new(COMPOSER_SET, &package.name, &package.version))
        .collect();
    sort_unique(&mut packages);
    Ok(packages)
}
