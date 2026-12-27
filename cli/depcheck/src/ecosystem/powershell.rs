use alloc::collections::BTreeMap;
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

#[inline]
pub fn parse_powershell_manifest(raw: &str) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let table = parsed(raw)?;
    let mut deps = BTreeMap::new();
    let modules = table
        .get("RequiredModules")
        .map(Entry::items)
        .unwrap_or_default();
    for (_, module) in modules {
        let (name, spec) = match module {
            Value::Table(fields) => (fields.text("ModuleName"), spec(fields)),
            Value::List(_) | Value::Null | Value::Text(_) | Value::Word(_) => {
                (module.text(), ANY.to_owned())
            }
        };
        if let Some(name) = name {
            put(
                &mut deps,
                name.to_lowercase(),
                DepInfo {
                    category: "prod".to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.to_owned(),
                    sha256: String::new(),
                    spec,
                },
            );
        }
    }
    Ok(deps)
}

#[inline]
pub fn parse_powershell_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    super::locked_versions(path, normalize_lower)
}

pub(crate) fn declares(requirements: &Path) -> Result<bool, DepcheckError> {
    let raw = dx_conflict::read_to_string(requirements).map_err(DepcheckError::ManifestIo)?;
    Ok(!parsed(&raw)?.0.is_empty())
}
