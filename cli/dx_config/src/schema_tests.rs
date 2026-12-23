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
    assert!(schema.is_valid(&toml_value("[families.go]\nlint = [\"typos\"]\n")));
    assert!(!schema.is_valid(&toml_value("skip_tool = []")));
}

#[test]
fn schema_lists_family_and_tool_ids() {
    let schema = validator();
    assert!(schema.is_valid(&toml_value(
        "skip_tools = [\"typos\"]\n[families.erlang]\nlint = [\"elvis\", \"+typos\"]\ntypecheck = [\"-dialyzer\"]\n"
    )));
    assert!(!schema.is_valid(&toml_value("[families.erlnag]\n")));
    assert!(!schema.is_valid(&toml_value("[families.erlang]\nlint = [\"elvs\"]\n")));
    assert!(!schema.is_valid(&toml_value("[families.erlang]\nlint = [\"dialyzer\"]\n")));
    assert!(!schema.is_valid(&toml_value("[families.rust]\nlint = [\"+yamllint\"]\n")));
    assert!(!schema.is_valid(&toml_value("[families.rust]\nlnit = []\n")));
    assert!(!schema.is_valid(&toml_value("skip_tools = [\"nope\"]\n")));
}
