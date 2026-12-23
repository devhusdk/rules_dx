use crate::vuln;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::paket::{self, Entry};

#[inline]
pub fn parse_paket_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let entries = paket::entries(input)
        .map_err(|error| DxError::failure(format!("invalid paket.lock: {error}")))?;
    let mut out: Vec<_> = entries
        .into_iter()
        .filter_map(|(_, entry)| {
            let (is_git, name, version) = match entry {
                Entry::Git(name, version) => (true, name, version),
                Entry::Package(name, version) => (false, name, version),
                Entry::Dependency(_) | Entry::Files(_) | Entry::Group(_) | Entry::Remote(_) => {
                    return None;
                }
            };
            Some(LockedPackage {
                is_git,
                ..LockedPackage::new("nuget", name, version)
            })
        })
        .collect();
    out.sort_by_cached_key(|package| {
        (
            vuln::package_identity("nuget", &package.name),
            package.name.clone(),
            package.version.clone(),
        )
    });
    out.dedup_by(|later, earlier| {
        earlier.is_git == later.is_git
            && earlier.version == later.version
            && vuln::package_identity("nuget", &earlier.name)
                == vuln::package_identity("nuget", &later.name)
    });
    Ok(out)
}
