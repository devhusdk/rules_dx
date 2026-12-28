#[cfg(test)]
mod tests {
    use dx_testing::{env_rlocation, read};

    #[test]
    fn rubocop_parses_the_pinned_ruby() {
        let config: yaml_serde::Value =
            yaml_serde::from_str(&read(&env_rlocation("CONFIG"))).expect("parse config.yml");
        let pins: serde_json::Value =
            serde_json::from_str(&read(&env_rlocation("PINS"))).expect("parse pins.json");
        let version = pins["portable_ruby"]["version"]
            .as_str()
            .expect("pinned ruby version");
        let (major_minor, _) = version.rsplit_once('.').expect("patch version");
        let target = config["AllCops"]["TargetRubyVersion"]
            .as_f64()
            .expect("TargetRubyVersion");
        assert_eq!(target.to_string(), major_minor);
    }
}
