use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;

/// Parse pubspec lock.
#[inline]
pub fn parse_pubspec_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let value: yaml_serde::Value = yaml_serde::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let packages = value
        .get("packages")
        .and_then(yaml_serde::Value::as_mapping)
        .ok_or_else(|| DxError::failure("invalid lock: missing packages"))?;
    let mut out = Vec::new();
    for (name, detail) in packages {
        let name_checked = name
            .as_str()
            .ok_or_else(|| DxError::failure("invalid lock: package name is not a string"))?;
        let field = |key: &str| detail.get(key).and_then(yaml_serde::Value::as_str);
        if field("source") != Some("hosted") {
            continue;
        }
        let version = field("version").ok_or_else(|| {
            DxError::failure(format!("invalid lock: {name_checked} has no version"))
        })?;
        out.push(LockedPackage::new("pub", name_checked, version));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    Ok(out)
}
