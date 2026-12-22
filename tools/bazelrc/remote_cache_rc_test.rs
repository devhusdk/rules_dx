#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::env_file;
    use std::collections::BTreeMap;
    use std::env;
    use std::process::Command;

    const HELPER_FLAG: &str = "--credential_helper=remote.buildbuddy.io=%workspace%/";

    type HelperCase<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

    fn root_rc() -> String {
        dx_testing::read(&env_file("DX_ROOT_BAZELRC"))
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
