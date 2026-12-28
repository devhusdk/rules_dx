use jsonschema::draft7;
use serde_json::Value;

pub const SPDX_2_3_SCHEMA: &str = include_str!(env!("DX_SPDX_2_3_SCHEMA"));

#[inline]
#[must_use]
pub fn schema_errors(instance: &Value) -> Vec<String> {
    let schema: Value = match serde_json::from_str(SPDX_2_3_SCHEMA) {
        Ok(schema) => schema,
        Err(error) => return vec![format!("vendored SPDX schema is not JSON: {error}")],
    };
    let validator = match draft7::new(&schema) {
        Ok(validator) => validator,
        Err(error) => return vec![format!("vendored SPDX schema does not compile: {error}")],
    };
    validator
        .iter_errors(instance)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect()
}

#[inline]
#[must_use]
pub fn spdx_errors(text: &str) -> Vec<String> {
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => return vec![format!("SPDX text is not JSON: {error}")],
    };
    let mut errors = schema_errors(&value);
    match serde_json::from_value::<dx_sbom::SpdxDocument>(value) {
        Ok(document) => errors.extend(dx_sbom::reference_errors(&document)),
        Err(error) => errors.push(format!("SPDX text is not a dx_sbom document: {error}")),
    }
    errors
}

#[cfg(test)]
mod tests;
