use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use crate::config::DxConfig;
use crate::curated_defaults_gen::{FAMILIES, OPT_IN_FAMILIES, SUPPORTED, TOOLS};

#[must_use]
pub fn dx_schema() -> String {
    let generator = SchemaSettings::draft07().into_generator();
    let mut schema = generator.into_root_schema_for::<DxConfig>();
    let _unused = schema.insert("title".to_owned(), "dx.toml".into());
    let mut value = schema.to_value();
    add_family_ids(&mut value);
    add_tool_ids(&mut value);
    format!("{value:#}\n")
}

#[must_use]
pub fn family_ids() -> Vec<&'static str> {
    let mut ids: Vec<&str> = FAMILIES
        .iter()
        .map(|family| family.id)
        .chain(OPT_IN_FAMILIES.iter().copied())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn add_family_ids(schema: &mut Value) {
    set(
        schema,
        &["properties", "families", "propertyNames"],
        json!({ "enum": family_ids() }),
    );
}

fn tool_id_items(tools: &[&str]) -> Value {
    let edits: Vec<String> = tools
        .iter()
        .flat_map(|id| [format!("+{id}"), format!("-{id}")])
        .collect();
    json!({ "anyOf": [{ "enum": tools }, { "enum": edits }] })
}

fn add_tool_ids(schema: &mut Value) {
    let Some(any_family) = schema.pointer("/definitions/FamilyConfig").cloned() else {
        return;
    };
    for family in SUPPORTED {
        let mut table = any_family.clone();
        for capability in ["lint", "format", "typecheck", "audit"] {
            set(
                &mut table,
                &["properties", capability, "items"],
                tool_id_items(family.capability(capability)),
            );
        }
        set(
            schema,
            &["properties", "families", "properties", family.id],
            table,
        );
    }
    set(
        schema,
        &["properties", "skip_tools", "items"],
        json!({ "enum": TOOLS }),
    );
}

fn set(schema: &mut Value, path: &[&str], value: Value) {
    let mut node = schema;
    for key in path {
        if node.is_null() {
            *node = Value::Object(Map::new());
        }
        let Some(map) = node.as_object_mut() else {
            return;
        };
        node = map.entry(*key).or_insert(Value::Null);
    }
    *node = value;
}
