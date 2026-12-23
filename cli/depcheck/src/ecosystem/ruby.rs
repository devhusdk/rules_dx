use alloc::collections::BTreeMap;
use dx_lockfiles::gemfile_lock;
use regex::Regex;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::normalize_lower;

#[inline]
pub fn parse_ruby_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let gem_re = Regex::new(r#"(?m)^\s*gem\s+["']([^"']+)["']\s*(?:,\s*["']([^"']*)["'])?"#)
        .map_err(DepcheckError::ManifestRegex)?;
    let optional_re = Regex::new(r"(?i)#\s*optional\b").map_err(DepcheckError::ManifestRegex)?;
    let platform_re = Regex::new(r"(?i)#\s*platform\b").map_err(DepcheckError::ManifestRegex)?;
    let mut deps = BTreeMap::new();
    for rawline in text.lines() {
        let line = rawline.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let low = line.to_lowercase();
        if low.starts_with("source ") || low.starts_with("ruby ") {
            continue;
        }
        let Some(caps) = gem_re.captures(line) else {
            continue;
        };
        let name = caps[1].to_owned();
        let ver = caps
            .get(2)
            .map(|found| found.as_str().to_owned())
            .unwrap_or_default();
        let spec = if ver.trim().is_empty() {
            "*".to_owned()
        } else {
            ver.trim().to_owned()
        };
        let _previous = deps.insert(
            normalize_lower(&name),
            DepInfo {
                category: "prod".to_owned(),
                optional: optional_re.is_match(line),
                package: String::new(),
                peer: false,
                platform: platform_re.is_match(line),
                raw: name,
                sha256: String::new(),
                spec,
            },
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_ruby_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(gemfile_lock::parse(&text)
        .map_err(DepcheckError::LockFile)?
        .gems
        .iter()
        .map(|gem| (normalize_lower(gem.name), gem.version.to_owned()))
        .collect())
}
