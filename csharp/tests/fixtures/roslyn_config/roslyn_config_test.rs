//! Checks the roslyn config reports the expected design rules.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use std::env;

    fn rule_ids(key: &str) -> BTreeSet<String> {
        let rel = env::var(key).unwrap_or_else(|_| panic!("{key} must name a sarif input"));
        let log = dx_testing::read_json(&dx_testing::resolve_runfiles(&rel)).expect("sarif json");
        log["runs"][0]["results"]
            .as_array()
            .expect("results array")
            .iter()
            .map(|result| result["ruleId"].as_str().expect("ruleId").to_owned())
            .collect()
    }

    #[test]
    fn the_config_reports_design_rules() {
        let found = rule_ids("DX_DESIGN_SARIF");
        assert!(found.contains("CA1008"), "{found:?}");
    }
}
