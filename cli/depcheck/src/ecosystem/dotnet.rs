use alloc::collections::BTreeMap;
use dx_lockfiles::paket::{self, Entry};
use regex::Regex;
use std::path::Path;

use crate::version::comma_bounds;
use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

#[inline]
pub fn parse_dotnet_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    for info in parse_dotnet_groups(path)?.into_values() {
        put(&mut deps, normalize_lower(&info.raw), info);
    }
    Ok(deps)
}

pub(crate) fn parse_dotnet_groups(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    let mut group = "main";
    let optional_re = Regex::new(r"(?i)//\s*optional\b").map_err(DepcheckError::ManifestRegex)?;
    let platform_re = Regex::new(r"(?i)//\s*platform\b").map_err(DepcheckError::ManifestRegex)?;
    for line in text.lines() {
        let words: Vec<&str> = paket::words(line).into_iter().map(|word| word.2).collect();
        let [kind, name, ref rest @ ..] = *words.as_slice() else {
            continue;
        };
        if kind.eq_ignore_ascii_case("group") {
            group = name;
        }
        if !kind.eq_ignore_ascii_case("nuget") {
            continue;
        }
        let bounds: Vec<&str> = rest
            .iter()
            .take_while(|word| {
                !word.contains(':') && !word.chars().all(|ch| ch.is_ascii_alphabetic())
            })
            .map(|word| word.trim_start_matches(['@', '!']))
            .collect();
        let spec = if bounds.is_empty() {
            "*".to_owned()
        } else {
            comma_bounds(&bounds.join(" "))
        };
        let category = if ["main", "prod", "compile"].contains(&group.to_lowercase().as_str()) {
            "prod"
        } else {
            "dev"
        };
        let _previous = deps.insert(
            group_key(group, name),
            DepInfo {
                category: category.to_owned(),
                optional: optional_re.is_match(line),
                package: String::new(),
                peer: false,
                platform: platform_re.is_match(line),
                raw: name.to_owned(),
                sha256: String::new(),
                spec,
            },
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_paket_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let mut group = "main";
    let mut packages = BTreeMap::new();
    for (_, entry) in paket::entries(&text).map_err(DepcheckError::LockFile)? {
        match entry {
            Entry::Group(name) => group = name,
            Entry::Git(name, version) | Entry::Package(name, version) => {
                let _previous = packages.insert(group_key(group, name), version.to_owned());
            }
            Entry::Dependency(_) | Entry::Files(_) | Entry::Remote(_) => {}
        }
    }
    Ok(packages)
}

fn group_key(group: &str, name: &str) -> String {
    let name = normalize_lower(name);
    if group.eq_ignore_ascii_case("main") {
        name
    } else {
        format!("{}/{name}", group.to_lowercase())
    }
}
