#![deny(clippy::indexing_slicing, clippy::string_slice)]

//! Validates SPDX and `CycloneDX` documents against their vendored schemas.

use dx_sbom::cyclonedx::{self, CycloneDxDocument};
use jsonschema::{Registry, RegistryBuilder, draft7};
use serde_json::Value;

/// The vendored `CycloneDX` 1.6 schema text.
pub const CYCLONEDX_1_6_SCHEMA: &str = include_str!(env!("DX_CYCLONEDX_1_6_SCHEMA"));

const CYCLONEDX_JSF_SCHEMA: &str = include_str!(env!("DX_CYCLONEDX_JSF_SCHEMA"));

const CYCLONEDX_SPDX_SCHEMA: &str = include_str!(env!("DX_CYCLONEDX_SPDX_SCHEMA"));

/// The vendored SPDX 2.3 schema text.
pub const SPDX_2_3_SCHEMA: &str = include_str!(env!("DX_SPDX_2_3_SCHEMA"));

/// Lists the SPDX 2.3 schema violations of a parsed document.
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

/// Lists schema and reference errors of SPDX JSON text.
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

/// Lists the `CycloneDX` 1.6 schema violations of a parsed document.
#[inline]
#[must_use]
pub fn cyclonedx_schema_errors(instance: &Value) -> Vec<String> {
    let parse = |text: &str| serde_json::from_str::<Value>(text).map_err(|error| error.to_string());
    let (bom, spdx, jsf) = match (
        parse(CYCLONEDX_1_6_SCHEMA),
        parse(CYCLONEDX_SPDX_SCHEMA),
        parse(CYCLONEDX_JSF_SCHEMA),
    ) {
        (Ok(bom), Ok(spdx), Ok(jsf)) => (bom, spdx, jsf),
        (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
            return vec![format!("vendored CycloneDX schema is not JSON: {error}")];
        }
    };
    let built = Registry::new()
        .add("http://cyclonedx.org/schema/spdx.schema.json", spdx)
        .and_then(|builder| builder.add("http://cyclonedx.org/schema/jsf-0.82.schema.json", jsf))
        .and_then(RegistryBuilder::prepare);
    let registry = match built {
        Ok(registry) => registry,
        Err(error) => return vec![format!("vendored CycloneDX schema registry: {error}")],
    };
    let validator = match draft7::options().with_registry(&registry).build(&bom) {
        Ok(validator) => validator,
        Err(error) => {
            return vec![format!(
                "vendored CycloneDX schema does not compile: {error}"
            )];
        }
    };
    validator
        .iter_errors(instance)
        .map(|error| format!("{}: {error}", error.instance_path()))
        .collect()
}

/// Lists schema and reference errors of `CycloneDX` JSON text.
#[inline]
#[must_use]
pub fn cyclonedx_errors(text: &str) -> Vec<String> {
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(error) => return vec![format!("CycloneDX text is not JSON: {error}")],
    };
    let mut errors = cyclonedx_schema_errors(&value);
    match serde_json::from_value::<CycloneDxDocument>(value) {
        Ok(document) => errors.extend(cyclonedx::reference_errors(&document)),
        Err(error) => errors.push(format!("CycloneDX text is not a dx_sbom document: {error}")),
    }
    errors
}

#[cfg(test)]
mod tests;
