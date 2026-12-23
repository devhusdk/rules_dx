use crate::locks::sort_unique;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::cpanfile_snapshot;

#[inline]
pub fn parse_cpanfile_snapshot(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut packages: Vec<_> = cpanfile_snapshot::distributions(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .iter()
        .map(|item| {
            let version = item.version.as_ref().ok_or_else(|| {
                DxError::failure(format!(
                    "cannot tell the version of {} from the snapshot",
                    item.release
                ))
            })?;
            Ok(LockedPackage::new("cpan", &item.name, version))
        })
        .collect::<Result<_, DxError>>()?;
    sort_unique(&mut packages);
    Ok(packages)
}
