use crate::locks;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::cargo::{self, Source};

#[inline]
pub fn parse_cargo_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let packages = cargo::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    if packages.is_empty() {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    }
    let mut out: Vec<LockedPackage> = packages
        .into_iter()
        .filter_map(|package| {
            let source = match package.source? {
                Source::Git(url) => PackageSource::Git(url),
                Source::Path => return None,
                Source::Registry => PackageSource::Registry,
            };
            Some(LockedPackage {
                revision: package.revision,
                source,
                ..LockedPackage::new("cargo", package.name, package.version)
            })
        })
        .collect();
    locks::sort_unique(&mut out);
    Ok(out)
}
