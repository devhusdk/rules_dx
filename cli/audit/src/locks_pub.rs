use crate::registry::registry_source;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;
use dx_lockfiles::pubspec_lock::{self, Source};

const PUB_DEV: [&str; 2] = ["https://pub.dev", "https://pub.dartlang.org"];

#[inline]
pub fn parse_pubspec_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let packages = pubspec_lock::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let mut out: Vec<_> = packages
        .into_iter()
        .filter_map(|package| {
            let source = match package.source {
                Source::Git(url) => PackageSource::Git(url),
                Source::Hosted(url) => registry_source(&url, &PUB_DEV),
                Source::Path(path) => PackageSource::Directory(path),
                Source::Sdk => return None,
            };
            Some(LockedPackage {
                revision: package.revision,
                source,
                ..LockedPackage::new("pub", package.name, package.version)
            })
        })
        .collect();
    out.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(out)
}
