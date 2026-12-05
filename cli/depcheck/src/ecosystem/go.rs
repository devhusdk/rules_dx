//! Dependency parsing for the go ecosystem.

use alloc::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::normalize_lower;

/// Parses the go manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_go_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let file = dx_gomod::parse_mod(&text).map_err(DepcheckError::ManifestParse)?;
    let mut deps = BTreeMap::new();
    for requirement in file.require {
        let marker = requirement.marker.unwrap_or_default().to_lowercase();
        let _previous = deps.insert(
            normalize_lower(&requirement.module),
            DepInfo {
                category: if is_dev(&marker) {
                    "dev".to_owned()
                } else {
                    "prod".to_owned()
                },
                optional: flagged(&marker, "depcheck:optional", "optional"),
                package: String::new(),
                peer: false,
                platform: flagged(&marker, "depcheck:platform", "platform"),
                raw: requirement.module,
                sha256: String::new(),
                spec: requirement.version,
            },
        );
    }
    Ok(deps)
}

/// Parses the go lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_go_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let mut pkgs = BTreeMap::new();
    for (module, version) in dx_gomod::parse_sum(&text).map_err(DepcheckError::LockParse)? {
        let _previous = pkgs.entry(normalize_lower(&module)).or_insert(version);
    }
    Ok(pkgs)
}

fn is_dev(marker: &str) -> bool {
    flagged(marker, "depcheck:test", "test")
}

fn flagged(marker: &str, prefixed: &str, word: &str) -> bool {
    marker.contains(prefixed) || marker.split_whitespace().any(|token| token == word)
}
