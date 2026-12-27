use alloc::collections::BTreeMap;
use dx_lockfiles::packages_props::{self, normal_version};
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{locked_versions, normalize_lower};

#[inline]
pub fn parse_dotnet_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let props = packages_props::parse(text).map_err(DepcheckError::ManifestFile)?;
    Ok(props
        .packages
        .into_iter()
        .map(|entry| {
            (
                normalize_lower(&entry.name),
                DepInfo {
                    category: "any".to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: entry.name,
                    sha256: String::new(),
                    spec: entry.version,
                },
            )
        })
        .collect())
}

#[inline]
pub fn parse_nuget_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    locked_versions(path, normalize_lower)
}

pub(crate) fn satisfies_nuget(spec: &str, locked: &str) -> bool {
    normal_version(spec).eq_ignore_ascii_case(&normal_version(locked))
}
