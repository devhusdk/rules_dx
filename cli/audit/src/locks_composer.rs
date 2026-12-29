use crate::locks::sort_unique;
use crate::registry::registry_source;
use crate::vuln::{LockedPackage, PackageSource};
use crate::vuln_address::is_public_address;
use dx_error::DxError;
use dx_lockfiles::composer;

const PACKAGIST: &str = "https://packagist.org/downloads";

pub(crate) const COMPOSER_SET: &str = "packagist";

#[inline]
pub fn parse_composer_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut packages: Vec<_> = composer::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .into_iter()
        .map(|package| LockedPackage {
            license: package.license.clone(),
            source: source(&package),
            revision: package.revision,
            ..LockedPackage::new(COMPOSER_SET, package.name, package.version)
        })
        .collect();
    sort_unique(&mut packages);
    Ok(packages)
}

fn source(package: &composer::Package) -> PackageSource {
    if let Some(ref path) = package.directory {
        return PackageSource::Directory(path.clone());
    }
    if package.branch {
        return PackageSource::Git(package.repository.clone().unwrap_or_default());
    }
    if let Some(ref url) = package.notification_url {
        return registry_source(url, &[PACKAGIST]);
    }
    match (&package.download, &package.repository) {
        (Some(url), _) if !is_public_address(url) => PackageSource::PrivateRegistry(url.clone()),
        (_, Some(url)) => PackageSource::Git(url.clone()),
        (_, None) => PackageSource::UnnamedRegistry,
    }
}
