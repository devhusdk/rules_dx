use alloc::collections::BTreeMap;
use dx_lockfiles::julia::{self, Release};
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

const STDLIB: &str = "stdlib";

#[inline]
pub fn parse_julia_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let project = julia::project(&text).map_err(DepcheckError::ManifestFile)?;
    let mut deps = BTreeMap::new();
    for (category, optional, table) in [
        ("prod", false, project.deps),
        ("prod", true, project.weakdeps),
        ("dev", false, project.extras),
    ] {
        for name in table.into_keys() {
            if deps.contains_key(&name) {
                continue;
            }
            put(
                &mut deps,
                name.clone(),
                DepInfo {
                    category: category.to_owned(),
                    optional,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name,
                    sha256: String::new(),
                    spec: "*".to_owned(),
                },
            );
        }
    }
    Ok(deps)
}

#[inline]
pub fn parse_julia_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let mut locked = BTreeMap::new();
    for package in julia::packages(&text).map_err(DepcheckError::LockFile)? {
        let version = locked
            .entry(package.name)
            .or_insert_with(|| STDLIB.to_owned());
        if let Release::Version(found) = package.release
            && version == STDLIB
        {
            *version = found;
        }
    }
    Ok(locked)
}
