use alloc::collections::BTreeMap;
use dx_lockfiles::composer;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

#[inline]
pub fn parse_php_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    for requirement in composer::requirements(&text).map_err(DepcheckError::ManifestFile)? {
        let name = requirement.name;
        if name == "php" || name.starts_with("ext-") || name.starts_with("lib-") {
            continue;
        }
        let category = if requirement.dev { "dev" } else { "prod" };
        put(
            &mut deps,
            normalize_lower(&name),
            DepInfo {
                category: category.to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: name,
                sha256: String::new(),
                spec: requirement.constraint,
            },
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_php_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(composer::packages(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .map(|package| (normalize_lower(&package.name), package.version))
        .collect())
}
