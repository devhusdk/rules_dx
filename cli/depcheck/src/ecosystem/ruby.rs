use alloc::collections::BTreeMap;
use dx_lockfiles::gemfile_lock;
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
pub fn parse_ruby_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps: BTreeMap<String, DepInfo> = BTreeMap::new();
    for gem in dx_gemfile::parse(text)
        .map_err(DepcheckError::Manifest)?
        .gems
    {
        let mut spec = if gem.requirements.is_empty() {
            "*".to_owned()
        } else {
            gem.requirements.join(", ")
        };
        let key = normalize_lower(&gem.name);
        if let Some(old) = deps.get_mut(&key) {
            if !old.spec.split(ANY).any(|other| other == spec) {
                old.spec = [old.spec.as_str(), &spec].join(ANY);
            }
            spec.clone_from(&old.spec);
        }
        let dev = gem
            .shared_groups()
            .iter()
            .all(|group| matches!(group.as_str(), "dev" | "test"));
        put(
            &mut deps,
            key,
            DepInfo {
                category: if dev { "dev" } else { "prod" }.to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: gem
                    .options
                    .iter()
                    .any(|option| matches!(option.key.as_str(), "platform" | "platforms")),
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
        .map(|gem| {
            let (version, _) = gemfile_lock::split_platform(gem.version);
            (normalize_lower(gem.name), version.to_owned())
        })
        .collect())
}
