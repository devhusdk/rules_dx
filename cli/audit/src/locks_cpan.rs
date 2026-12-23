use crate::locks::sort_unique;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::cpanfile_snapshot;

#[inline]
pub fn parse_cpanfile_snapshot(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut packages: Vec<_> = cpanfile_snapshot::distributions(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .iter()
        .map(|item| LockedPackage::new("cpan", &item.name, &item.version))
        .collect();
    sort_unique(&mut packages);
    Ok(packages)
}
