use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::julia::{self, Release};

#[inline]
pub fn parse_julia_manifest(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let mut out: Vec<_> = julia::packages(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?
        .into_iter()
        .filter_map(|package| {
            let version = match package.release {
                Release::Stdlib => return None,
                Release::Version(ref version) => version.as_str(),
                Release::Git | Release::Path => "",
            };
            Some(LockedPackage {
                is_git: package.release == Release::Git,
                is_private: package.release == Release::Path,
                ..LockedPackage::new("julia", package.name, version)
            })
        })
        .collect();
    locks::sort_unique(&mut out);
    Ok(out)
}
