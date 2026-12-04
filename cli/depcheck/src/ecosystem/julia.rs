use std::collections::BTreeMap;
use std::path::Path;

use crate::toml_util::parse_toml_file;
use crate::{DepInfo, DepcheckError};

use super::put;

pub fn parse_julia_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut deps = BTreeMap::new();
    for (category, optional, key) in [
        ("prod", false, "deps"),
        ("prod", true, "weakdeps"),
        ("dev", false, "extras"),
    ] {
        let Some(table) = data.get(key).and_then(|v| v.as_table()) else {
            continue;
        };
        for name in table.keys() {
            if deps.contains_key(name) {
                continue;
            }
            put(
                &mut deps,
                name.clone(),
                DepInfo {
                    spec: "*".to_owned(),
                    category: category.to_owned(),
                    optional,
                    platform: false,
                    raw: name.clone(),
                    peer: false,
                    sha256: String::new(),
                    package: String::new(),
                },
            );
        }
    }
    Ok(deps)
}

pub fn parse_julia_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let data = parse_toml_file(path)?;
    let mut locked = BTreeMap::new();
    let Some(packages) = data
        .get("deps")
        .and_then(|v| v.as_table())
        .or_else(|| data.as_table())
    else {
        return Ok(locked);
    };
    for (name, entries) in packages {
        let Some(entries) = entries.as_array() else {
            continue;
        };
        let version = entries
            .iter()
            .find_map(|entry| {
                let v = entry.get("version")?;
                v.as_str()
            })
            .unwrap_or("stdlib");
        locked.insert(name.clone(), version.to_owned());
    }
    Ok(locked)
}
