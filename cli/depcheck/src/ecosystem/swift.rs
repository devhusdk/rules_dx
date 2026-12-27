use alloc::collections::BTreeMap;
use regex::Regex;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use dx_ecosystems::Ecosystem;
use dx_lockfiles::package_resolved;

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

#[inline]
#[must_use]
pub fn module_candidates(lock: &Path, package: &str) -> Vec<String> {
    let manifest = lock.parent().map(|dir| {
        dir.join(".build/checkouts")
            .join(package)
            .join(Ecosystem::SwiftPm.manifest_name())
    });
    let text = manifest
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let from_checkout: Vec<String> = Regex::new(r#"\.library\(\s*name:\s*"([^"]+)""#).map_or_else(
        |_| Vec::new(),
        |re| {
            re.captures_iter(&text)
                .map(|caps| caps[1].to_owned())
                .collect()
        },
    );
    if !from_checkout.is_empty() {
        return from_checkout;
    }
    let camel = |name: &str| -> String {
        name.split(['-', '_', '.'])
            .map(|word| {
                let mut chars = word.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                    .unwrap_or_default()
            })
            .collect()
    };
    let mut names = vec![camel(package)];
    if let Some(rest) = package.strip_prefix("swift-") {
        names.push(camel(rest));
    }
    names
}
