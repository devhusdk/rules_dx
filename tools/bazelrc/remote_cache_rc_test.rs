#[cfg(test)]
mod tests {
    use dx_testing::env_file;

    const CIRCUIT_BREAKER: &str = "circuit_breaker";

    fn lines(text: &str) -> Vec<&str> {
        text.lines().map(str::trim).collect()
    }

    fn root_rc() -> String {
        dx_testing::read_text(&env_file("DX_ROOT_BAZELRC"))
    }

    #[test]
    fn the_ci_config_builds_locally_when_the_remote_cache_fails() {
        let preset = dx_preset::render("rules_dx");
        let preset = lines(&preset);
        for flag in [
            "common:ci --remote_local_fallback",
            "common:ci --incompatible_remote_local_fallback_for_remote_cache",
        ] {
            assert!(preset.contains(&flag), "the preset lacks {flag}");
        }
        let root = root_rc();
        assert!(
            lines(&root).contains(&"common:ci --experimental_remote_downloader_local_fallback"),
            "the root bazelrc lacks the downloader fallback of --config=ci"
        );
    }

    #[test]
    fn the_contributor_cache_is_read_only_and_falls_back_to_local_builds() {
        let root = root_rc();
        let root = lines(&root);
        for flag in [
            "common:bb-ro --config=bb",
            "common:bb-ro --noremote_upload_local_results",
            "common:bb-ro --remote_local_fallback",
            "common:bb-ro --incompatible_remote_local_fallback_for_remote_cache",
            "try-import %workspace%/.dx/local/remote_cache.bazelrc",
        ] {
            assert!(root.contains(&flag), "the root bazelrc lacks {flag}");
        }
    }

    #[test]
    fn no_remote_config_opens_a_circuit_breaker() {
        assert!(!root_rc().contains(CIRCUIT_BREAKER));
        assert!(!dx_preset::render("rules_dx").contains(CIRCUIT_BREAKER));
    }
}
