use alloc::collections::BTreeMap;
use dx_lockfiles::cpanfile;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

#[inline]
pub fn parse_perl_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    for requirement in cpanfile::requirements(&text).map_err(DepcheckError::ManifestFile)? {
        let name = requirement.module;
        if name == "perl" {
            continue;
        }
        let keyword = requirement.keyword.as_str();
        let category = match (keyword, requirement.phase.as_str()) {
            ("test_requires", _) | (_, "test" | "develop" | "author") => "dev",
            ("build_requires" | "configure_requires", _) | (_, "build" | "configure") => "build",
            _ => "prod",
        };
        let version = requirement
            .version
            .map_or_else(String::new, |found| found.text);
        put(
            &mut deps,
            name.clone(),
            DepInfo {
                category: category.to_owned(),
                optional: matches!(keyword, "recommends" | "suggests"),
                package: String::new(),
                peer: false,
                platform: false,
                raw: name,
                sha256: String::new(),
                spec: perl_spec(&version),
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
    let mut modules = BTreeMap::new();
    let mut provides = false;
    for line in text.lines() {
        let indent = line.len().saturating_sub(line.trim_start().len());
        let item = line.trim();
        if indent <= 4 {
            provides = indent == 4 && item == "provides:";
        } else if provides
            && indent == 6
            && let Some((module, version)) = item.split_once(' ')
        {
            let _previous = modules.insert(module.to_owned(), version.trim().to_owned());
        }
    }
    Ok(modules)
}
