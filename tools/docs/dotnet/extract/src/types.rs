use crate::DotnetExtractError;
use serde::Deserialize;

pub(super) const SCHEMA: &str = "dx.dotnet-api/1";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Api {
    pub(super) assembly: String,
    pub(super) items: Vec<Item>,
    pub(super) language: String,
    pub(super) schema: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    #[serde(default)]
    pub(super) display_name: String,
    pub(super) doc_id: String,
    #[serde(default)]
    pub(super) examples: Vec<String>,
    #[serde(default)]
    pub(super) file: String,
    #[serde(default)]
    pub(super) implements: Vec<String>,
    #[serde(default)]
    pub(super) incomplete: Vec<String>,
    pub(super) kind: String,
    #[serde(default)]
    pub(super) line: u64,
    pub(super) name: String,
    #[serde(default)]
    pub(super) params: Vec<Param>,
    #[serde(default)]
    pub(super) parent_doc_id: Option<String>,
    #[serde(default)]
    pub(super) remarks: String,
    #[serde(default)]
    pub(super) returns: Option<Returns>,
    #[serde(default)]
    pub(super) signature: String,
    #[serde(default)]
    pub(super) summary: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Param {
    #[serde(default)]
    pub(super) doc: String,
    pub(super) name: String,
    #[serde(rename = "type", default)]
    pub(super) type_name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Returns {
    #[serde(default)]
    pub(super) doc: String,
    #[serde(rename = "type", default)]
    pub(super) type_name: String,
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
