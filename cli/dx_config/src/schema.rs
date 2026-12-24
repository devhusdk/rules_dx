use schemars::generate::SchemaSettings;

use crate::config::DxConfig;

#[must_use]
pub fn dx_schema() -> String {
    let generator = SchemaSettings::draft07().into_generator();
    let mut schema = generator.into_root_schema_for::<DxConfig>();
    let _unused = schema.insert("title".to_owned(), "dx.toml".into());
    format!("{:#}\n", schema.to_value())
}
