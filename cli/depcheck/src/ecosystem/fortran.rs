use alloc::collections::BTreeMap;
use std::path::Path;

use toml::Value;

use crate::{DepInfo, DepcheckError};

use crate::toml_util::parse_toml;

use super::{normalize_lower, put};

#[inline]
pub fn parse_fortran_manifest(text: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml(text)?;
    let mut deps = BTreeMap::new();
    for (table, category) in [("dependencies", "prod"), ("dev-dependencies", "dev")] {
        put_table(&mut deps, data.get(table), category);
    }
    for (kind, category) in [("executable", "prod"), ("test", "dev"), ("example", "dev")] {
        let targets = data.get(kind).and_then(|found| found.as_array());
        for target in targets.into_iter().flatten() {
            put_table(&mut deps, target.get("dependencies"), category);
        }
    }
    Ok(deps)
}

fn put_table(deps: &mut BTreeMap<String, DepInfo>, table: Option<&Value>, category: &str) {
    let Some(entries) = table.and_then(|found| found.as_table()) else {
        return;
    };
    for (name, value) in entries {
        let spec = value
            .as_str()
            .or_else(|| value.get("version")?.as_str())
            .filter(|line| !line.trim().is_empty())
            .unwrap_or("*");
        put(
            deps,
            normalize_lower(name),
            DepInfo {
                category: category.to_owned(),
                optional: false,
                package: String::new(),
                peer: false,
                platform: false,
                raw: name.clone(),
                sha256: String::new(),
                spec: spec.trim().to_owned(),
            },
        );
    }
}

#[inline]
pub fn parse_fortran_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    super::locked_versions(path, normalize_lower)
}
