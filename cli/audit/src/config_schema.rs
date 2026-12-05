use schemars::JsonSchema;
use schemars::generate::SchemaSettings;

use crate::exception::SecurityFile;
use crate::license_policy::LicensesFile;

fn render<T>(title: &str) -> String
where
    T: JsonSchema,
{
    let generator = SchemaSettings::draft07().into_generator();
    let mut schema = generator.into_root_schema_for::<T>();
    drop(schema.insert("title".to_owned(), title.into()));
    format!("{:#}\n", schema.as_value())
}

#[must_use]
/// Security config schema.
#[inline]
pub fn security_schema() -> String {
    render::<SecurityFile>("security.toml")
}

#[must_use]
/// Licenses config schema.
#[inline]
pub fn licenses_schema() -> String {
    render::<LicensesFile>("license.toml")
}

#[cfg(test)]
#[path = "config_schema_tests.rs"]
mod config_schema_tests;
