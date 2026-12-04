use std::collections::BTreeSet;

fn rule_ids(env: &str) -> BTreeSet<String> {
    let rel = std::env::var(env).unwrap_or_else(|_| panic!("{env} must name a sarif input"));
    let log = dx_testing::read_json(&dx_testing::resolve_runfiles(&rel)).expect("sarif json");
    log["runs"][0]["results"]
        .as_array()
        .expect("results array")
        .iter()
        .map(|result| result["ruleId"].as_str().expect("ruleId").to_owned())
        .collect()
}

#[test]
fn strict_adds_a_design_rule_and_keeps_every_standard_finding() {
    let standard = rule_ids("DX_STANDARD_SARIF");
    let strict = rule_ids("DX_STRICT_SARIF");
    assert!(!standard.contains("CA1008"), "standard {standard:?}");
    assert!(strict.contains("CA1008"), "strict {strict:?}");
    assert!(
        standard.is_subset(&strict),
        "strict dropped a standard finding"
    );
}

#[test]
fn standard_sets_no_severities_so_the_sdk_default_applies() {
    let rel = std::env::var("DX_STANDARD_TEMPLATE").expect("DX_STANDARD_TEMPLATE names a config");
    let text = std::fs::read_to_string(dx_testing::resolve_runfiles(&rel)).expect("read config");
    let settings: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && *line != "is_global = true")
        .collect();
    assert!(settings.is_empty(), "standard configures {settings:?}");
}
