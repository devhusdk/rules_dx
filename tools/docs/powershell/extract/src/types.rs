use crate::PowershellExtractError;
use alloc::collections::BTreeMap;
use serde::Deserialize;

pub(super) const SCHEMA: &str = "dx.powershell.api/1";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Api {
    pub(super) files: Vec<File>,
    #[serde(default)]
    pub(super) manifest: Option<Manifest>,
    pub(super) pwsh: String,
    pub(super) schema: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    #[serde(default)]
    pub(super) aliases_to_export: Option<Names>,
    #[serde(default)]
    pub(super) functions_to_export: Option<Names>,
    #[serde(default)]
    pub(super) module_version: Option<String>,
    pub(super) rel: String,
    #[serde(default)]
    pub(super) root_module: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub(super) enum Names {
    All(String),
    List(Vec<String>),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    pub(super) exports: Exports,
    pub(super) functions: Vec<Function>,
    pub(super) rel: String,
    #[serde(default)]
    pub(super) unresolved_uses: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Exports {
    pub(super) functions: Vec<String>,
    pub(super) kind: ExportKind,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum ExportKind {
    Dynamic,
    Literal,
    None,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Function {
    pub(super) aliases: Vec<String>,
    #[serde(default)]
    pub(super) cmdlet_binding: Option<CmdletBinding>,
    #[serde(default)]
    pub(super) help: Option<Help>,
    pub(super) line: u64,
    pub(super) name: String,
    pub(super) output_types: Vec<String>,
    pub(super) params: Vec<Parameter>,
    #[serde(default)]
    pub(super) scope: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct CmdletBinding {
    #[serde(default)]
    pub(super) default_set: Option<String>,
    pub(super) positional_binding: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Parameter {
    pub(super) aliases: Vec<String>,
    pub(super) name: String,
    pub(super) sets: Vec<ParameterSet>,
    #[serde(default, rename = "type")]
    pub(super) type_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct ParameterSet {
    pub(super) mandatory: bool,
    pub(super) name: String,
    pub(super) pipeline: bool,
    #[serde(default)]
    pub(super) position: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Help {
    pub(super) description: String,
    pub(super) examples: Vec<String>,
    pub(super) notes: String,
    pub(super) outputs: Vec<String>,
    pub(super) parameters: BTreeMap<String, String>,
    pub(super) synopsis: String,
}

pub(super) fn parse_api(json: &str) -> Result<Api, PowershellExtractError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(PowershellExtractError::MalformedApi)?;
    match value.get("schema").and_then(serde_json::Value::as_str) {
        Some(SCHEMA) => {}
        Some(other) => {
            return Err(PowershellExtractError::UnsupportedSchema {
                schema: other.to_owned(),
            });
        }
        None => return Err(PowershellExtractError::NoSchema),
    }
    serde_json::from_value(value).map_err(PowershellExtractError::ApiShape)
}
