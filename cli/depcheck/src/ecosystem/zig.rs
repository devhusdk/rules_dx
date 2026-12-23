use alloc::collections::BTreeMap;
use dx_lockfiles::zon;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

#[inline]
pub fn parse_zig_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    Ok(zon::dependencies(&text)
        .map_err(DepcheckError::ManifestFile)?
        .into_iter()
        .filter(|(_, dependency)| dependency.path.is_none())
        .map(|(name, dependency)| {
            let info = DepInfo {
                category: "prod".to_owned(),
                optional: dependency.lazy,
                package: String::new(),
                peer: false,
                platform: false,
                raw: name.clone(),
                sha256: dependency.hash.unwrap_or_default(),
                spec: "*".to_owned(),
            };
            (name, info)
        })
        .collect())
}

#[inline]
pub fn parse_zig_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    super::locked_versions(path, str::to_owned)
}
