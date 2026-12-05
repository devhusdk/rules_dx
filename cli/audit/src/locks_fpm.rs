use crate::locks;
use crate::locks::sort_unique;
use crate::vuln::LockedPackage;
use dx_error::DxError;

pub(crate) const FPM_SET: &str = "fpm";

/// Parse fpm lock.
#[inline]
pub fn parse_fpm_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid fpm lock: {error}")))?;
    let packages = value
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| DxError::failure("invalid fpm lock: missing packages"))?;
    let mut out = Vec::new();
    for package in packages {
        let field = |key: &str| {
            package
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
        };
        let (name, version) = (field("name"), field("version"));
        if name.is_empty() || version.is_empty() {
            return Err(DxError::failure(
                "invalid fpm lock: package without a version",
            ));
        }
        out.push(LockedPackage::new(FPM_SET, name, version));
    }
    sort_unique(&mut out);
    Ok(out)
}
