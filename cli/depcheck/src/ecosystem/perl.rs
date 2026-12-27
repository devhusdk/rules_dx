use alloc::collections::BTreeMap;
use dx_cpanfile::Need;
use dx_lockfiles::cpanfile_snapshot;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

#[inline]
pub fn parse_perl_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    for module in dx_cpanfile::parse(text)
        .map_err(DepcheckError::Manifest)?
        .modules
    {
        let category = match module.group() {
            "test" | "dev" => "dev",
            "build" | "configure" => "build",
            _ => "prod",
        };
        put(
            &mut deps,
            module.name.clone(),
            DepInfo {
                category: category.to_owned(),
                optional: module.need != Need::Requires,
                package: String::new(),
                peer: false,
                platform: false,
                raw: module.name,
                sha256: String::new(),
                spec: perl_spec(&module.version),
            },
        );
    }
    Ok(deps)
}

fn perl_spec(raw: &str) -> String {
    let version = raw.trim();
    let bare = version
        .strip_prefix('v')
        .unwrap_or(version)
        .starts_with(|ch: char| ch.is_ascii_digit());
    match version {
        "" | "0" => "*".to_owned(),
        _ if bare => format!(">= {version}"),
        _ => version.to_owned(),
    }
}

#[inline]
pub fn parse_perl_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(cpanfile_snapshot::distributions(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .flat_map(|item| item.provides)
        .map(|module| (module.name, module.version))
        .collect())
}
