use crate::locks::sort_unique;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::hub;

#[inline]
pub fn parse_dx_lock(set: &str, text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<_> = hub::packages(text)
        .map_err(|error| DxError::failure(format!("invalid {set} lock: {error}")))?
        .into_iter()
        .map(|package| LockedPackage::new(set, package.name, package.version))
        .collect();
    sort_unique(&mut out);
    Ok(out)
}
