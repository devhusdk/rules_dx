use alloc::collections::BTreeMap;
use dx_ecosystems::Ecosystem;
use dx_psd1::{Entry, Table, Value};
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::{normalize_lower, put};

const ANY: &str = "*";

fn parsed(raw: &str) -> Result<Table, DepcheckError> {
    dx_psd1::parse(raw).map_err(|error| DepcheckError::ManifestParse(error.to_string()))
}

fn spec(fields: &Table) -> String {
    let (min, max) = fields.text("RequiredVersion").map_or_else(
        || (fields.text("ModuleVersion"), fields.text("MaximumVersion")),
        |exact| (Some(exact), Some(exact)),
    );
    let bounds: Vec<String> = [(">=", min), ("<=", max)]
        .into_iter()
        .filter_map(|(sign, version)| version.map(|found| format!("{sign} {found}")))
        .collect();
    if bounds.is_empty() {
        ANY.to_owned()
    } else {
        bounds.join(", ")
    }
}

fn dep(raw: &str, spec: String) -> DepInfo {
    DepInfo {
        category: "prod".to_owned(),
        optional: false,
        package: String::new(),
        peer: false,
        platform: false,
        raw: raw.to_owned(),
        sha256: String::new(),
        spec,
    }
}

fn is_gallery_list(manifest: &Path) -> bool {
    manifest
        .file_name()
        .is_some_and(|name| name == Ecosystem::PowerShell.manifest_name())
}

fn listed(table: Table) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = BTreeMap::new();
    for Entry { name, value, .. } in table.0 {
        let Value::Text(version) = value else {
            return Err(DepcheckError::ManifestParse(format!(
                "{name} needs a version in quotes"
            )));
        };
        put(&mut deps, name.to_lowercase(), dep(&name, version));
    }
    Ok(deps)
}

#[inline]
pub fn parse_powershell_manifest(
    manifest: &Path,
    raw: &str,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let table = parsed(raw)?;
    if is_gallery_list(manifest) {
        return listed(table);
    }
    let mut deps = BTreeMap::new();
    let modules = table
        .get("RequiredModules")
        .map(Entry::items)
        .unwrap_or_default();
    for (_, module) in modules {
        let (name, bounds) = match module {
            Value::Table(fields) => (fields.text("ModuleName"), spec(fields)),
            Value::List(_) | Value::Null | Value::Text(_) | Value::Word(_) => {
                (module.text(), ANY.to_owned())
            }
        };
        if let Some(name) = name {
            put(&mut deps, name.to_lowercase(), dep(name, bounds));
        }
    }
    Ok(deps)
}

#[inline]
pub fn parse_powershell_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    super::locked_versions(path, normalize_lower)
}
