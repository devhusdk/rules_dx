use crate::locks;
use crate::registry::registry_source;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::cargo::{self, Source};

const CRATES_IO: [&str; 2] = [
    "https://github.com/rust-lang/crates.io-index",
    "https://index.crates.io",
];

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
                Source::Registry(url) => registry_source(&url, &CRATES_IO),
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
