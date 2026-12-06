//! Tests the `FSharpLint` configuration.

fn rules(env: &str) -> Vec<String> {
    let text = std::fs::read_to_string(dx_testing::env_file(env)).expect("read lint output");
    text.lines()
        .map(|line| {
            let record: dx_testing::serde_json::Value = dx_testing::serde_json::from_str(line)
                .unwrap_or_else(|err| panic!("bad lint line {line}: {err}"));
            record["rule"].as_str().expect("rule").to_owned()
        })
        .collect()
}

#[test]
fn the_config_reports_every_default_rule_and_more() {
    let default = rules("DX_DEFAULT_LINT");
    let config = rules("DX_CONFIG_LINT");
    let missing: Vec<&String> = default
        .iter()
        .filter(|rule| !config.contains(rule))
        .collect();
    assert_eq!(
        missing,
        Vec::<&String>::new(),
        "default {default:?} config {config:?}"
    );
    assert!(
        config.iter().any(|rule| !default.contains(rule)),
        "default {default:?} config {config:?}"
    );
}
