use crate::vuln::LockedPackage;
use dx_error::DxError;
use crate::locks;

const JULIA_SET: &str = "julia";

/// Parse julia manifest.
#[inline]
pub fn parse_julia_manifest(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let table: toml::Table =
        toml::from_str(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    match table.get("manifest_format").and_then(toml::Value::as_str) {
        Some("2.0") => {}
        Some(other) => {
            return Err(DxError::failure(format!(
                "unsupported lock format {other}; regenerate it with Julia 1.7 or newer (format 2.0)"
            )));
        }
        None => {
            return Err(DxError::failure(
                "unsupported lock format 1.0; regenerate it with Julia 1.7 or newer (format 2.0)",
            ));
        }
    }
    let mut out = Vec::new();
    if let Some(deps) = table.get("deps").and_then(toml::Value::as_table) {
        for (name, entries) in deps {
            let entries_array = entries.as_array().ok_or_else(|| {
                DxError::failure(format!("invalid lock: deps.{name} is not a list"))
            })?;
            for entry in entries_array {
                let Some(version) = entry.get("version").and_then(toml::Value::as_str) else {
                    continue;
                };
                out.push(LockedPackage::new(JULIA_SET, name, version));
            }
        }
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}
