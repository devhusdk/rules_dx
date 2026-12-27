use alloc::collections::BTreeMap;
use dx_gomod::GoReplacementTarget;
use std::path::Path;

use crate::unused::Origin;
use crate::{DepInfo, DepcheckError};

use super::{manifest_text, normalize_lower};

pub(crate) fn origins(text: &str) -> Result<BTreeMap<String, Origin>, DepcheckError> {
    let file = dx_gomod::parse_mod(text).map_err(DepcheckError::ManifestParse)?;
    let mut found = BTreeMap::new();
    for requirement in &file.require {
        let module = &requirement.module;
        let replaced = file.replacement_for(module, &requirement.version);
        let origin = if requirement.indirect || file.has_tool_in(module) {
            Origin::Indirect
        } else if replaced
            .is_some_and(|entry| matches!(entry.target, GoReplacementTarget::FilePath(_)))
        {
            Origin::Path
        } else {
            continue;
        };
        let _previous = found.insert(normalize_lower(module), origin);
    }
    Ok(found)
}

#[inline]
pub fn go_module(manifest: &Path) -> Result<String, DepcheckError> {
    let text = manifest_text(manifest)?;
    Ok(dx_gomod::parse_mod(&text)
        .map_err(DepcheckError::ManifestParse)?
        .module)
}

#[inline]
pub fn parse_go_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let file = dx_gomod::parse_mod(text).map_err(DepcheckError::ManifestParse)?;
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

#[inline]
pub fn parse_go_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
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
