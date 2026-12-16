#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::env_file;
    use std::collections::BTreeMap;
    use std::env;
    use std::process::Command;

    const CIRCUIT_BREAKER: &str = "circuit_breaker";

    const HELPER_FLAG: &str = "--credential_helper=remote.buildbuddy.io=%workspace%/";

    type HelperCase<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

    fn lines(text: &str) -> Vec<&str> {
        text.lines().map(str::trim).collect()
    }

    fn root_rc() -> String {
        dx_testing::read(&env_file("DX_ROOT_BAZELRC"))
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

    fn host_helpers() -> BTreeMap<String, String> {
        root_rc()
            .lines()
            .filter_map(|line| {
                let (config, flag) = line.trim().split_once(' ')?;
                let host = config.strip_prefix("common:")?;
                let helper = flag.strip_prefix(HELPER_FLAG)?;
                Some((host.to_owned(), helper.to_owned()))
            })
            .collect()
    }

    fn helper_json(helper: &str, vars: &[(&str, &str)]) -> String {
        let done = Command::new(dx_testing::resolve_runfiles(helper))
            .arg("get")
            .env_remove("BUILDBUDDY_API_KEY")
            .env_remove("REMOTE_CACHE_HEADER")
            .envs(vars.iter().copied())
            .run_output()
            .unwrap_or_else(|error| panic!("run {helper}: {error}"));
        assert!(
            done.status.success(),
            "{helper}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    #[test]
    fn every_host_reads_the_cache_key_through_a_helper_it_can_run() {
        let helpers = host_helpers();
        for host in ["linux", "macos", "windows"] {
            assert!(
                helpers
                    .get(host)
                    .is_some_and(|helper| dx_testing::resolve_runfiles(helper).is_file()),
                "common:{host} names no credential helper in the root bazelrc: {helpers:?}"
            );
        }
        let helper = helpers
            .get(env::consts::OS)
            .unwrap_or_else(|| panic!("no helper for {}", env::consts::OS));
        let key = ("BUILDBUDDY_API_KEY", "k3y");
        let header = ("REMOTE_CACHE_HEADER", "x-t=s3cr3t");
        let cases: &[HelperCase<'_>] = &[
            (
                "key",
                &[key],
                r#"{"headers":{"x-buildbuddy-api-key":["k3y"]}}"#,
            ),
            ("header", &[header], r#"{"headers":{"x-t":["s3cr3t"]}}"#),
            (
                "header wins over key",
                &[key, header],
                r#"{"headers":{"x-t":["s3cr3t"]}}"#,
            ),
            ("nothing set", &[], r#"{"headers":{}}"#),
            (
                "empty key",
                &[("BUILDBUDDY_API_KEY", "")],
                r#"{"headers":{}}"#,
            ),
            (
                "empty header",
                &[("REMOTE_CACHE_HEADER", "")],
                r#"{"headers":{}}"#,
            ),
        ];
        for &(name, vars, want) in cases {
            assert_eq!(helper_json(helper, vars), want, "{helper}: {name}");
        }
    }
}
