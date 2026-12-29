#[cfg(test)]
mod tests {
    use dx_plan::plan;
    use dx_preset::{DEFAULT_REPO, render};
    use quality_commands::exec::{FIXED_ENV, hermetic_env};
    use std::collections::BTreeMap;
    use std::path::Path;

    #[test]
    fn dx_settings_are_the_rust_setup_flags() {
        let rust: Vec<String> = dx_families::setup_flags(["rust"])
            .into_iter()
            .flat_map(|(_, flags)| flags)
            .collect();
        let preset = render(DEFAULT_REPO);
        for verb in ["build", "test", "coverage", "run"] {
            for setting in plan::settings_for(DEFAULT_REPO, verb) {
                let line = format!("build {setting}");
                assert!(
                    rust.contains(&line),
                    "dx adds `{setting}` to `{verb}`, but rust/lang.json has no `{line}` setup flag"
                );
                assert!(
                    !preset.contains(&setting),
                    "`{setting}` needs @rules_rust; keep it out of the shared preset"
                );
            }
        }
    }

    #[test]
    fn actions_and_quality_tools_get_the_same_fixed_values() {
        let preset = render(DEFAULT_REPO);
        for option in ["--action_env=", "--host_action_env="] {
            let start = format!("common {option}");
            let set: BTreeMap<&str, &str> = preset
                .lines()
                .filter_map(|line| line.strip_prefix(&start)?.split_once('='))
                .collect();
            assert_eq!(set, BTreeMap::from(FIXED_ENV), "{option}");
        }
    }

    #[test]
    fn a_tool_in_the_jvm_host_gets_the_environment_of_a_spawned_tool() {
        let hosted: BTreeMap<String, String> =
            serde_json::from_str(&std::env::var("DX_HOSTED_ENV").unwrap()).unwrap();
        let spawned: BTreeMap<String, String> = hermetic_env(Path::new("scratch"), &[], &[])
            .into_iter()
            .map(|(key, value)| (key.into_string().unwrap(), value.into_string().unwrap()))
            .filter(|(_, value)| value != "scratch")
            .collect();
        assert_eq!(hosted, spawned);
    }
}
