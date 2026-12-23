use alloc::collections::BTreeMap;
use dx_lockfiles::paket::{self, Entry};
use regex::Regex;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::normalize_lower;

#[inline]
pub fn parse_dotnet_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    let mut group = "Main".to_owned();
    let group_re = Regex::new(r"(?i)^group\s+(\S+)").map_err(DepcheckError::ManifestRegex)?;
    let nuget_re = Regex::new(r"(?i)^nuget\s+(\S+)(?:\s+([^\s/]\S*))?(.*)$")
        .map_err(DepcheckError::ManifestRegex)?;
    let optional_re = Regex::new(r"(?i)//\s*optional\b").map_err(DepcheckError::ManifestRegex)?;
    let platform_re = Regex::new(r"(?i)//\s*platform\b").map_err(DepcheckError::ManifestRegex)?;
    for rawline in text.lines() {
        let line = rawline.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let low = line.to_lowercase();
        if low.starts_with("source ") || low.starts_with("framework:") {
            continue;
        }
        if let Some(caps) = group_re.captures(line) {
            caps[1].clone_into(&mut group);
            continue;
        }
        let Some(caps) = nuget_re.captures(line) else {
            continue;
        };
        let name = caps[1].to_owned();
        let ver = caps.get(2).map_or("*", |found| found.as_str()).to_owned();
        let rest = caps.get(3).map_or("", |found| found.as_str());
        let category = if ["main", "prod", "compile"].contains(&group.to_lowercase().as_str()) {
            "prod"
        } else {
            "dev"
        };
        let _previous = deps.insert(
            normalize_lower(&name),
            DepInfo {
                category: category.to_owned(),
                optional: optional_re.is_match(rest),
                package: String::new(),
                peer: false,
                platform: platform_re.is_match(rest),
                raw: name,
                sha256: String::new(),
                spec: ver,
            },
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_paket_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(paket::entries(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .filter_map(|(_, entry)| match entry {
            Entry::Git(name, version) | Entry::Package(name, version) => {
                Some((name.to_lowercase(), version.to_owned()))
            }
            Entry::Dependency(_) | Entry::Files(_) | Entry::Group(_) | Entry::Remote(_) => None,
        })
        .collect())
}
