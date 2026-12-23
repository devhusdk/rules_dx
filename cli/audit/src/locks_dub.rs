use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_lockfiles::dub::{self, Selection};

pub(crate) const DUB_SET: &str = "dub";

#[inline]
pub fn parse_dub_selections(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let selections = dub::selections(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    Ok(selections
        .iter()
        .filter_map(|(name, selection)| match *selection {
            Selection::Path => None,
            Selection::Repository(ref version) => Some(LockedPackage {
                is_git: true,
                ..LockedPackage::new(DUB_SET, name, version)
            }),
            Selection::Version(ref version) => Some(LockedPackage::new(DUB_SET, name, version)),
        })
        .collect())
}
