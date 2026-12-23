use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::pubspec_lock::{self, Source};

#[inline]
pub fn parse_pubspec_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let packages = pubspec_lock::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let mut out: Vec<_> = packages
        .into_iter()
        .filter(|package| package.source == Source::Hosted)
        .map(|package| LockedPackage::new("pub", package.name, package.version))
        .collect();
    out.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(out)
}
