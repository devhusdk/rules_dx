use alloc::collections::BTreeMap;
use dx_manifest::Format as _;
use dx_mix_exs::MixExs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

fn dep_info(raw: &str, spec: &str, category: &str, optional: bool) -> DepInfo {
    DepInfo {
        category: category.to_owned(),
        optional,
        package: String::new(),
        peer: false,
        platform: false,
        raw: raw.to_owned(),
        sha256: String::new(),
        spec: if spec.trim().is_empty() || spec.contains(" or ") {
            "*".to_owned()
        } else {
            spec.trim().to_owned()
        },
    }
}

#[inline]
pub fn parse_hex_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    for package in MixExs
        .read(text)
        .map_err(DepcheckError::Manifest)?
        .dependencies
    {
        let category = match package.group.as_str() {
            "" | "prod" => "prod",
            _ => "dev",
        };
        let optional = package
            .options
            .iter()
            .filter_map(|option| option.strip_prefix("optional:"))
            .any(|value| value.trim() == "true");
        put(
            &mut deps,
            normalize_lower(&package.name),
            dep_info(&package.name, &package.requirement, category, optional),
        );
    }
    Ok(deps)
}

#[inline]
pub fn parse_hex_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    super::locked_versions(path, normalize_lower)
}
