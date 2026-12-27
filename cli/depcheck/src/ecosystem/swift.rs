use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use dx_lockfiles::{hub, package_resolved};

use super::put;

fn identity(location: &str) -> String {
    let last = location
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    last.strip_suffix(".git").unwrap_or(last).to_lowercase()
}

#[inline]
pub fn parse_swift_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let contents = dx_package_swift::parse(text).map_err(DepcheckError::Manifest)?;
    let specs: BTreeMap<String, String> = contents
        .packages
        .into_iter()
        .filter(|package| !package.is_local())
        .map(|package| {
            let spec = if package.requirement.is_empty() {
                "*".to_owned()
            } else {
                package.requirement
            };
            (identity(&package.location), spec)
        })
        .collect();
    let mut deps = BTreeMap::new();
    let mut referenced = Vec::new();
    for product in contents.products {
        let Some((package, spec)) = product
            .package
            .and_then(|package| specs.get_key_value(&identity(&package)))
        else {
            continue;
        };
        referenced.push(package);
        let category = if product.in_test { "dev" } else { "prod" };
        put(
            &mut deps,
            product.name.clone(),
            dep_info(product.name, category, package, spec),
        );
    }
    for (package, spec) in &specs {
        if !referenced.contains(&package) {
            let _previous = deps.insert(
                package.clone(),
                dep_info(package.clone(), "prod", package, spec),
            );
        }
    }
    Ok(deps)
}

fn dep_info(raw: String, category: &str, package: &str, spec: &str) -> DepInfo {
    DepInfo {
        category: category.to_owned(),
        optional: false,
        package: package.to_owned(),
        peer: false,
        platform: false,
        raw,
        sha256: String::new(),
        spec: spec.to_owned(),
    }
}

#[inline]
pub fn parse_swift_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(DepcheckError::LockIo)?;
    Ok(package_resolved::pins(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .map(|pin| {
            let locked = pin.version.or(pin.branch).or(pin.revision);
            (identity(&pin.identity), locked.unwrap_or_default())
        })
        .collect())
}

pub(crate) fn undeclared_modules(
    lock: &Path,
    declared: &BTreeMap<String, DepInfo>,
) -> Result<Vec<String>, DepcheckError> {
    let text = dx_conflict::read_to_string(lock).map_err(DepcheckError::LockIo)?;
    let taken: BTreeSet<&str> = declared.values().map(|dep| dep.package.as_str()).collect();
    let (known, undeclared): (Vec<_>, Vec<_>) = hub::provides(&text)
        .map_err(DepcheckError::LockFile)?
        .into_iter()
        .partition(|entry| taken.contains(identity(&entry.0).as_str()));
    let covered: BTreeSet<String> = known.into_iter().flat_map(|entry| entry.1).collect();
    Ok(undeclared
        .into_iter()
        .flat_map(|entry| entry.1)
        .filter(|module| !covered.contains(module))
        .collect())
}
