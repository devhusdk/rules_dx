use crate::vuln::LockedPackage;
use dx_error::DxError;
use crate::locks;

pub(in crate) const DUB_SET: &str = "dub";

/// Parse dub selections.
#[inline]
pub fn parse_dub_selections(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let root: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let versions = root
        .get("versions")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| DxError::failure("invalid lock: missing versions"))?;
    let mut out = Vec::new();
    for (name, entry) in versions {
        let version = entry
            .as_str()
            .or_else(|| entry.get("version").and_then(serde_json::Value::as_str))
            .ok_or_else(|| DxError::failure(format!("invalid lock: no version for {name}")))?;
        out.push(LockedPackage::new(DUB_SET, name, version));
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(out)
}
