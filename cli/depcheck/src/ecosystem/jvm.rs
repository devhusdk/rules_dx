use alloc::collections::BTreeMap;
use dx_manifest::{Format as _, VersionCatalog};
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{keyed_strings, lock_json, normalize_lower};

#[inline]
pub fn parse_jvm_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let catalog = VersionCatalog.read(text).map_err(DepcheckError::Manifest)?;
    Ok(catalog
        .dependencies
        .into_iter()
        .map(|found| {
            (
                normalize_lower(&found.name),
                DepInfo {
                    category: "any".to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: found.name,
                    sha256: String::new(),
                    spec: if found.requirement.is_empty() {
                        "*".to_owned()
                    } else {
                        found.requirement
                    },
                },
            )
        })
        .collect())
}

pub(crate) fn declares(path: &Path) -> Result<bool, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    Ok(!parse_jvm_manifest(&text)?.is_empty())
}

#[inline]
pub fn parse_jvm_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(keyed_strings(
        &lock_json(path)?,
        "artifacts",
        "version",
        normalize_lower,
    ))
}

#[inline]
pub fn parse_maven_artifacts_list(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let deps = parse_jvm_manifest(&text)?;
    if deps.is_empty() {
        return Err(DepcheckError::NoMavenCoords);
    }
    Ok(deps)
}
