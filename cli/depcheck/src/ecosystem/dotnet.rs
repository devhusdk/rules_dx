use alloc::collections::BTreeMap;
use dx_lockfiles::paket::{self, Entry};
use regex::Regex;
use std::path::Path;

use crate::version::{comma_bounds, same_version, satisfies_non_semver};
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
        let options = rest.iter().position(|word| word.contains(':'));
        let (own, _) = rest.split_at(options.unwrap_or(rest.len()));
        let (bounds, statuses) = split_statuses(own);
        let spec = if bounds.is_empty() {
            "*".to_owned()
        } else {
            let bounds: Vec<&str> = bounds
                .iter()
                .chain(statuses)
                .map(|word| word.trim_start_matches(['@', '!']))
                .collect();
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

fn is_status(word: &str) -> bool {
    word.chars().all(|ch| ch.is_ascii_alphabetic())
}

fn split_statuses<'all, 'text>(
    words: &'all [&'text str],
) -> (&'all [&'text str], &'all [&'text str]) {
    let first = words.iter().position(|word| is_status(word));
    words.split_at(first.unwrap_or(words.len()))
}

pub(crate) fn satisfies_paket(spec: &str, locked: &str) -> bool {
    let words: Vec<&str> = spec.split_whitespace().collect();
    let (bounds, statuses) = split_statuses(&words);
    let release = locked.split_once('-').and_then(|(release, suffix)| {
        let allowed = statuses.iter().any(|status| {
            let rest = suffix.strip_prefix(status);
            *status == "prerelease"
                || rest.is_some_and(|rest| !rest.starts_with(|ch: char| ch.is_ascii_alphabetic()))
        });
        allowed.then_some(release)
    });
    bounds.join(" ").split(',').all(|bound| {
        let version = bound.trim();
        let lowest = [">=", "~>"]
            .iter()
            .find_map(|op| version.strip_prefix(op))
            .unwrap_or_else(|| version.strip_prefix('=').unwrap_or(version));
        satisfies_non_semver(bound, locked)
            || !version.starts_with("==")
                && release.is_some_and(|release| same_version(lowest.trim(), release))
    })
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
            Entry::Dependency(_) | Entry::File(..) | Entry::Files(_) | Entry::Remote(..) => {}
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
