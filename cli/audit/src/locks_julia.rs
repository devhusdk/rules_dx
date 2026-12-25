use crate::locks;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::julia::{self, Release};

#[inline]
pub fn parse_julia_manifest(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<_> = julia::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .into_iter()
        .filter_map(|package| {
            let is_git = package.release == Release::Git || package.repository.is_some();
            let version = match package.release {
                Release::Stdlib => return None,
                Release::Version(version) => version,
                Release::Git | Release::Path => String::new(),
            };
            let source = match package.path {
                Some(path) => PackageSource::Directory(path),
                None if is_git => PackageSource::Git(package.repository.unwrap_or_default()),
                None => PackageSource::Registry,
            };
            Some(LockedPackage {
                revision: package.revision,
                source,
                ..LockedPackage::new("julia", package.name, version)
            })
        })
        .collect();
    locks::sort_unique(&mut out);
    Ok(out)
}
