use crate::schema::dx_schema;

fn validator() -> jsonschema::Validator {
    jsonschema::validator_for(&serde_json::from_str(&dx_schema()).unwrap()).unwrap()
}

fn toml_value(text: &str) -> serde_json::Value {
    toml::from_str(text).unwrap()
}

#[test]
fn schema_accepts_a_config_and_rejects_typos() {
    let schema = validator();
    assert!(schema.is_valid(&toml_value("[coverage]\nmin = 80\n")));
    assert!(!schema.is_valid(&toml_value("[coverage]\nminimum = 80\n")));
}
