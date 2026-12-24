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

    fn sarif_text(key: &str) -> String {
        let rel = env::var(key).unwrap_or_else(|_| panic!("{key} must name a sarif input"));
        dx_testing::read(&dx_testing::resolve_runfiles(&rel))
    }

    #[test]
    fn the_log_has_no_timings_and_only_execroot_relative_paths() {
        let text = sarif_text("DX_DESIGN_SARIF");
        assert!(
            !text.contains("xecutionTime"),
            "timing field left in the log"
        );
        assert!(
            !text.contains("file://"),
            "absolute file URI left in the log"
        );
        let log = dx_testing::read_json(&dx_testing::resolve_runfiles(
            &env::var("DX_DESIGN_SARIF").expect("sarif input"),
        ))
        .expect("sarif json");
        let uri = &log["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]
            ["uri"];
        assert_eq!(uri, "csharp/tests/fixtures/roslyn_config/Design.cs");
    }

    #[test]
    fn the_config_reports_design_rules() {
        let found = rule_ids("DX_DESIGN_SARIF");
        assert!(found.contains("CA1008"), "{found:?}");
    }

    #[test]
    fn a_signed_target_with_a_resource_has_no_compiler_errors() {
        let found = rule_ids("DX_SIGNED_SARIF");
        assert!(!found.iter().any(|id| id.starts_with("CS")), "{found:?}");
    }

    #[test]
    fn a_target_without_analyzers_keeps_its_severities_and_additional_files() {
        let found = rule_ids("DX_ANALYZERS_OFF_SARIF");
        assert!(!found.contains("CA1008"), "{found:?}");
        assert!(found.contains("CA1502"), "{found:?}");
    }

    #[test]
    fn a_target_cannot_exclude_the_sdk_analyzers() {
        let found = rule_ids("DX_ANALYZERS_EXCLUDED_SARIF");
        assert!(found.contains("CA1008"), "{found:?}");
    }
}
