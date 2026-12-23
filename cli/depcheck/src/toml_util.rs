use std::path::Path;

pub(crate) fn toml_string(value: &toml::Value) -> Option<String> {
    match value {
        toml::Value::String(text) => Some(text.clone()),
        toml::Value::Integer(i) => Some(i.to_string()),
        toml::Value::Float(item) => Some(item.to_string()),
        toml::Value::Boolean(right) => Some(right.to_string()),
        toml::Value::Datetime(_) | toml::Value::Array(_) | toml::Value::Table(_) => None,
    }
}

pub(crate) fn toml_bool(value: &toml::Value) -> bool {
    value.as_bool().unwrap_or(false)
}

pub(crate) fn parse_toml_lock(path: &Path) -> Result<toml::Value, crate::DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(crate::DepcheckError::LockIo)?;
    toml::from_str(&text).map_err(crate::DepcheckError::lock_toml(&text))
}

pub(crate) fn parse_toml_file(path: &Path) -> Result<toml::Value, crate::DepcheckError> {
    let text = dx_conflict::read_to_string(path).map_err(crate::DepcheckError::ManifestIo)?;
    toml::from_str(&text).map_err(crate::DepcheckError::manifest_toml(&text))
}
