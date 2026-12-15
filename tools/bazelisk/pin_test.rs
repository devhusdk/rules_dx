#[cfg(test)]
mod tests {
    use dx_testing::env_file;

    const PIN_ENV: &str = "tools/bazelisk/pin.env";

    fn pin(key: &str) -> String {
        dx_testing::read(&env_file("DX_BAZELISK_PIN"))
            .lines()
            .filter_map(|line| line.split_once('='))
            .find(|(name, _)| name.trim() == key)
            .map(|(_, value)| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| panic!("{PIN_ENV} sets no {key}"))
    }

    fn yaml_values(text: &str, key: &str) -> Vec<String> {
        let prefix = format!("{key}:");
        text.lines()
            .filter_map(|line| line.trim().strip_prefix(prefix.as_str()))
            .map(|value| value.trim().trim_matches(['"', '\'']).to_owned())
            .collect()
    }

    fn drift(path: &str, text: &str, key: &str, want: &str) -> Vec<String> {
        yaml_values(text, key)
            .into_iter()
            .filter(|value| value != want)
            .map(|value| format!("{path}: {key} is {value}; set it to {want}, the {PIN_ENV} pin"))
            .collect()
    }

    #[test]
    fn yaml_values_read_quoted_and_bare_values_of_the_exact_key() {
        let text = "env:\n  BAZELISK_VERSION: \"1.2.3\"\n  BAZELISK_SHA256: abc\n    with:\n      bazelisk-version: ${{ env.BAZELISK_VERSION }}\n  OTHER_BAZELISK_VERSION: \"9\"\n";
        assert_eq!(yaml_values(text, "BAZELISK_VERSION"), ["1.2.3"]);
        assert_eq!(yaml_values(text, "BAZELISK_SHA256"), ["abc"]);
        assert_eq!(
            drift("x.yml", text, "BAZELISK_VERSION", "1.2.4"),
            [format!(
                "x.yml: BAZELISK_VERSION is 1.2.3; set it to 1.2.4, the {PIN_ENV} pin"
            )]
        );
    }

    #[test]
    fn every_workflow_pins_the_bazelisk_version_of_pin_env() {
        let want = pin("BAZELISK_VERSION");
        let mut pinned_anywhere = false;
        let mut gaps = Vec::new();
        for path in dx_testing::workflow_files() {
            let text = dx_testing::read(&dx_testing::resolve_runfiles(&path));
            pinned_anywhere |= !yaml_values(&text, "BAZELISK_VERSION").is_empty();
            gaps.extend(drift(&path, &text, "BAZELISK_VERSION", &want));
        }
        assert!(pinned_anywhere, "no workflow sets BAZELISK_VERSION");
        assert!(gaps.is_empty(), "{}", gaps.join("\n"));
    }

    fn assert_pinned_once(path: &str, text: &str, pins: &[(&str, &str)]) {
        for &(key, pin_key) in pins {
            assert_eq!(
                yaml_values(text, key).len(),
                1,
                "{path} sets {key} once"
            );
            let gaps = drift(path, text, key, &pin(pin_key));
            assert!(gaps.is_empty(), "{}", gaps.join("\n"));
        }
    }

    #[test]
    fn the_gitlab_job_downloads_the_pinned_linux_amd64_bazelisk() {
        let path = "ci/gitlab/dx.gitlab-ci.yml";
        let text = dx_testing::read(&env_file("DX_GITLAB_CI"));
        assert_pinned_once(
            path,
            &text,
            &[
                ("BAZELISK_VERSION", "BAZELISK_VERSION"),
                ("BAZELISK_SHA256", "BAZELISK_SHA256_LINUX_AMD64"),
            ],
        );
        assert!(
            text.contains("bazelisk-linux-amd64"),
            "{path} no longer downloads bazelisk-linux-amd64; compare its BAZELISK_SHA256 with the matching {PIN_ENV} entry"
        );
    }

    #[test]
    fn the_adopted_update_workflow_pins_the_bazelisk_version_of_pin_env() {
        let text = dx_testing::read(&env_file("DX_ADOPT_UPDATE_WORKFLOW"));
        assert_pinned_once(
            "cli/adopt/templates/dx-update.yml",
            &text,
            &[("BAZELISK_VERSION", "BAZELISK_VERSION")],
        );
    }
}
