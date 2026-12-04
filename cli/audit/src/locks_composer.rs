use crate::locks::sort_unique;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use crate::locks;

pub(in crate) const COMPOSER_SET: &str = "packagist";

/// Parse composer lock.
#[inline]
pub fn parse_composer_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let root: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let mut out = Vec::new();
    for key in ["packages", "packages-dev"] {
        let Some(entries) = root.get(key) else {
            continue;
        };
        let entries_array = entries
            .as_array()
            .ok_or_else(|| DxError::failure(format!("invalid lock: {key} is not a list")))?;
        for entry in entries_array {
            let field = |name: &str| entry.get(name).and_then(serde_json::Value::as_str);
            let name = field("name").ok_or_else(|| {
                DxError::failure(format!("invalid lock: {key} entry has no name"))
            })?;
            let version = field("version")
                .ok_or_else(|| DxError::failure(format!("invalid lock: {name} has no version")))?;
            if version.starts_with("dev-") || version.ends_with("-dev") {
                continue;
            }
            let version_stripped = version.strip_prefix('v').unwrap_or(version);
            out.push(LockedPackage::new(COMPOSER_SET, name, version_stripped));
        }
    }
    sort_unique(&mut out);
    Ok(out)
}
