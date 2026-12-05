use crate::DotnetExtractError;
use serde::Deserialize;

pub(super) const SCHEMA: &str = "dx.dotnet-api/1";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Api {
    pub assembly: String,
    pub items: Vec<Item>,
    pub language: String,
    pub schema: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    #[serde(default)]
    pub display_name: String,
    pub doc_id: String,
    #[serde(default)]
    pub examples: Vec<String>,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub implements: Vec<String>,
    #[serde(default)]
    pub incomplete: Vec<String>,
    pub kind: String,
    #[serde(default)]
    pub line: u64,
    pub name: String,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default)]
    pub parent_doc_id: Option<String>,
    #[serde(default)]
    pub remarks: String,
    #[serde(default)]
    pub returns: Option<Returns>,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub summary: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Param {
    #[serde(default)]
    pub doc: String,
    pub name: String,
    #[serde(rename = "type", default)]
    pub type_name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Returns {
    #[serde(default)]
    pub doc: String,
    #[serde(rename = "type", default)]
    pub type_name: String,
}

pub(super) fn parse_api(json: &str) -> Result<Api, DotnetExtractError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(DotnetExtractError::MalformedApi)?;
    match value.get("schema").and_then(serde_json::Value::as_str) {
        Some(SCHEMA) => {}
        Some(other) => {
            return Err(DotnetExtractError::UnsupportedSchema {
                schema: other.to_owned(),
            });
        }
        None => return Err(DotnetExtractError::NoSchema),
    }
    serde_json::from_value(value).map_err(DotnetExtractError::ApiShape)
}
