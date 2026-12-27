use alloc::collections::{BTreeMap, BTreeSet};
use dx_lockfiles::{cabal, cabal_freeze};
use std::path::Path;
use std::sync::OnceLock;

use crate::{DepInfo, DepcheckError, LockVersions};

use super::{push_version, put};

const PINS: &str = include_str!("../../../../haskell/pins.json");

pub(crate) fn ships_with_ghc(name: &str) -> bool {
    static PACKAGES: OnceLock<BTreeSet<String>> = OnceLock::new();
    PACKAGES.get_or_init(boot_packages).contains(name)
}

fn boot_packages() -> BTreeSet<String> {
    serde_json::from_str::<serde_json::Value>(PINS)
        .ok()
        .and_then(|pins| {
            Some(
                pins.get("boot_packages")?
                    .as_object()?
                    .values()
                    .filter_map(serde_json::Value::as_object)
                    .flat_map(serde_json::Map::keys)
                    .cloned()
                    .collect(),
            )
        })
        .unwrap_or_default()
}

#[inline]
pub fn parse_haskell_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let package = cabal::package(text).map_err(DepcheckError::ManifestFile)?;
    let mut deps = BTreeMap::new();
    for depend in package.depends {
        let name = depend.name;
        if name == "base" || name.eq_ignore_ascii_case(&package.name) {
            continue;
        }
        put(
            &mut deps,
            name.clone(),
            DepInfo {
                category: if depend.dev { "dev" } else { "prod" }.to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: name,
                sha256: String::new(),
                spec: haskell_spec(&depend.constraint),
            },
        );
    }
    Ok(deps)
}

fn haskell_spec(raw: &str) -> String {
    let range = raw.trim();
    if range.is_empty() || range.contains("||") || range.contains('{') {
        return "*".to_owned();
    }
    let parts: Vec<String> = range
        .split("&&")
        .map(|clause| {
            let part = clause.trim().replace(' ', "");
            let converted = part
                .strip_prefix("^>=")
                .map(|rest| format!("~{rest}"))
                .or_else(|| {
                    part.strip_prefix("==").map(|rest| {
                        rest.strip_suffix(".*")
                            .map_or_else(|| format!("=={rest}"), |prefix| format!("~{prefix}"))
                    })
                });
            converted.unwrap_or(part)
        })
        .collect();
    parts.join(", ")
}

#[inline]
pub fn parse_haskell_lock(path: &Path) -> Result<LockVersions, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let mut pkgs = LockVersions::new();
    for pin in cabal_freeze::pins(&text).map_err(DepcheckError::LockFile)? {
        push_version(&mut pkgs, pin.name, pin.version);
    }
    Ok(pkgs)
}
