use alloc::collections::BTreeMap;
use dx_lockfiles::{gemfile, gemfile_lock};
use regex::Regex;
use std::path::Path;

use crate::version::satisfies_non_semver;
use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

const ANY: &str = " || ";

pub(crate) fn satisfies_ruby(spec: &str, locked: &str) -> bool {
    spec.split(ANY)
        .any(|declared| satisfies_non_semver(declared, locked))
}

#[inline]
pub fn parse_ruby_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let optional_re = Regex::new(r"(?i)#\s*optional\b").map_err(DepcheckError::ManifestRegex)?;
    let platform_re = Regex::new(r"(?i)#\s*platform\b").map_err(DepcheckError::ManifestRegex)?;
    let mut deps: BTreeMap<String, DepInfo> = BTreeMap::new();
    for gem in gemfile::gems(&text).map_err(DepcheckError::ManifestFile)? {
        let bounds: Vec<&str> = gem
            .requirements
            .iter()
            .map(|bound| bound.text.trim())
            .filter(|bound| !bound.is_empty())
            .collect();
        let mut spec = if bounds.is_empty() {
            "*".to_owned()
        } else {
            bounds.join(", ")
        };
        let key = normalize_lower(&gem.name);
        // The lock follows one branch of an `if`, so any declaration of the gem may hold.
        if let Some(old) = deps.get_mut(&key) {
            if !old.spec.split(ANY).any(|other| other == spec) {
                old.spec = [old.spec.as_str(), &spec].join(ANY);
            }
            spec.clone_from(&old.spec);
        }
        put(
            &mut deps,
            key,
            DepInfo {
                category: if gem.dev { "dev" } else { "prod" }.to_owned(),
                optional: optional_re.is_match(&gem.statement),
                package: String::new(),
                peer: false,
                platform: platform_re.is_match(&gem.statement),
                raw: gem.name,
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
